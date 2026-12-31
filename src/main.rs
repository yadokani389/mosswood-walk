#[cfg(not(target_arch = "wasm32"))]
use bevy::window::{CursorGrabMode, CursorOptions};
use bevy::{
    gltf::GltfMeshName,
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    light::{
        CascadeShadowConfigBuilder, Cascades, DirectionalLightShadowMap, FogVolume,
        NotShadowCaster, SimulationLightSystems, VolumetricFog, VolumetricLight, cascade::Cascade,
    },
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use bevy_rapier3d::prelude::*;
use std::collections::HashMap;

const SPAWN: Vec3 = Vec3::new(4., 1.47, 15.7);

#[derive(Resource)]
struct Walk {
    velocity: Vec3,
    yaw: f32,
    pitch: f32,
    sprint: f32,
    active: bool,
    flight: Option<Vec3>,
    speed: f32,
}

impl Default for Walk {
    fn default() -> Self {
        Self {
            velocity: Vec3::ZERO,
            yaw: -0.27,
            pitch: -0.09,
            active: false,
            flight: None,
            speed: 6.,
            sprint: std::env::var("MOSS_SPRINT")
                .ok()
                .and_then(|s| s.parse().ok())
                .filter(|v| (2.4..=7.).contains(v))
                .unwrap_or(4.6),
        }
    }
}

fn main() {
    let mut app = App::new();
    #[cfg(not(target_arch = "wasm32"))]
    let smoke = std::env::args().any(|a| a == "--smoke");
    #[cfg(target_arch = "wasm32")]
    let defaults = DefaultPlugins.set(AssetPlugin {
        meta_check: bevy::asset::AssetMetaCheck::Never,
        ..default()
    });
    #[cfg(not(target_arch = "wasm32"))]
    let defaults = DefaultPlugins.set(bevy::render::RenderPlugin {
        synchronous_pipeline_compilation: true,
        ..default()
    });
    let plugins = defaults.set(WindowPlugin {
        primary_window: Some(Window {
            #[cfg(target_arch = "wasm32")]
            canvas: Some("#forest".into()),
            #[cfg(target_arch = "wasm32")]
            fit_canvas_to_parent: true,
            title: "Mosswood".into(),
            resolution: (1280, 720).into(),
            ..default()
        }),
        ..default()
    });
    #[cfg(not(target_arch = "wasm32"))]
    let plugins = if smoke && std::env::var_os("MOSS_OFFSCREEN").is_some() {
        app.add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(
            std::time::Duration::ZERO,
        ))
        .add_systems(Startup, smoke::offscreen.after(view));
        plugins.disable::<bevy::winit::WinitPlugin>()
    } else {
        plugins
    };
    app.add_plugins(plugins)
        .add_plugins(MaterialPlugin::<River>::default())
        .add_plugins(MaterialPlugin::<MossySurface>::default())
        .add_systems(Update, (shade_river, shade_moss))
        .add_plugins(forest)
        .add_systems(Startup, view)
        .add_systems(
            PostUpdate,
            forest_shadows
                .after(SimulationLightSystems::UpdateDirectionalLightCascades)
                .before(SimulationLightSystems::UpdateLightFrusta),
        )
        .add_systems(Update, forest_rim.before(shade_moss))
        .add_systems(Update, (pointer, controls, walk, overlay).chain())
        .add_systems(
            PostUpdate,
            follow
                .after(PhysicsSet::Writeback)
                .before(TransformSystems::Propagate),
        );
    #[cfg(not(target_arch = "wasm32"))]
    if smoke {
        app.add_systems(
            PostUpdate,
            smoke::capture
                .after(follow)
                .before(TransformSystems::Propagate),
        );
    }
    app.run();
}

#[cfg(not(target_arch = "wasm32"))]
mod smoke;
#[cfg(test)]
mod tests;

#[derive(Asset, AsBindGroup, Reflect, Clone)]
struct Current {
    #[uniform(100)]
    speed: f32,
}

const RIVER_SHADER: Handle<Shader> =
    bevy::asset::uuid_handle!("f842c9fa-b847-4574-bd9b-43f1a06f977e");

impl MaterialExtension for Current {
    fn fragment_shader() -> ShaderRef {
        RIVER_SHADER.into()
    }
}

type River = ExtendedMaterial<StandardMaterial, Current>;

fn shade_river(
    mut commands: Commands,
    parts: Query<(Entity, &GltfMeshName, &MeshMaterial3d<StandardMaterial>), Added<GltfMeshName>>,
    materials: Res<Assets<StandardMaterial>>,
    mut rivers: ResMut<Assets<River>>,
) {
    for (entity, name, handle) in &parts {
        if name.0.starts_with("River •") {
            let mut base = materials.get(&handle.0).unwrap().clone();
            base.ior = 1.333;
            base.reflectance = 0.35;
            base.specular_transmission = 0.8;
            base.thickness = 0.16;
            let river = rivers.add(River {
                base,
                extension: Current { speed: 0.17 },
            });
            commands
                .entity(entity)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert(MeshMaterial3d(river));
        }
    }
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
struct Moss {
    #[texture(100)]
    #[sampler(101)]
    albedo: Handle<Image>,
    #[texture(102)]
    normal: Handle<Image>,
    #[texture(103)]
    roughness: Handle<Image>,
}

const MOSS_SHADER: Handle<Shader> =
    bevy::asset::uuid_handle!("3ad3e1b6-1e28-41c4-afbc-3019a2949505");

impl MaterialExtension for Moss {
    fn fragment_shader() -> ShaderRef {
        MOSS_SHADER.into()
    }
}

type MossySurface = ExtendedMaterial<StandardMaterial, Moss>;

fn shade_moss(
    mut commands: Commands,
    parts: Query<
        (
            Entity,
            &bevy::gltf::GltfMaterialName,
            &MeshMaterial3d<StandardMaterial>,
        ),
        Added<GltfMeshName>,
    >,
    forest: Res<Forest>,
    files: Res<Assets<Gltf>>,
    source: Res<Assets<bevy::gltf::GltfMaterial>>,
    materials: Res<Assets<StandardMaterial>>,
    mut surfaces: ResMut<Assets<MossySurface>>,
) {
    if parts.is_empty() {
        return;
    }
    let file = files.get(&forest.0).unwrap();
    let scan = source.get(&file.named_materials["Moss"]).unwrap();
    let mut cache = HashMap::new();
    for (entity, name, handle) in &parts {
        if !matches!(name.0.as_str(), "Granite" | "Bark") {
            continue;
        }
        let material = cache.entry(handle.id()).or_insert_with(|| {
            surfaces.add(MossySurface {
                base: materials.get(&handle.0).unwrap().clone(),
                extension: Moss {
                    albedo: scan.base_color_texture.clone().unwrap(),
                    normal: scan.normal_map_texture.clone().unwrap(),
                    roughness: scan.metallic_roughness_texture.clone().unwrap(),
                },
            })
        });
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(material.clone()));
    }
}

#[derive(Resource)]
struct Forest(Handle<Gltf>);

fn forest(app: &mut App) {
    app.init_resource::<Walk>()
        .add_plugins(RapierPhysicsPlugin::<NoUserData>::default())
        .add_systems(
            Startup,
            |mut commands: Commands, server: Res<AssetServer>| {
                commands.insert_resource(Forest(server.load(if cfg!(target_arch = "wasm32") {
                    "forest.gltf"
                } else {
                    "forest.glb"
                })));
            },
        )
        .add_systems(
            Update,
            spawn_forest.run_if(not(any_with_component::<WorldAssetRoot>)),
        )
        .add_systems(Update, animate_whitewater)
        .add_systems(PostUpdate, prepare.after(TransformSystems::Propagate));
}

fn filter_map(image: &mut Image) {
    use bevy::render::render_resource::TextureFormat;
    let desc = &mut image.texture_descriptor;
    let size = desc.size.width;
    if desc.mip_level_count != 1
        || size != desc.size.height
        || !size.is_power_of_two()
        || !matches!(
            desc.format,
            TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb
        )
    {
        return;
    }
    let Some(data) = image.data.as_mut() else {
        return;
    };
    let srgb = desc.format.is_srgb();
    let linear: [f32; 256] = std::array::from_fn(|v| Srgba::gamma_function(v as f32 / 255.0));
    let mut stride = size as usize * 4;
    data.reserve(data.len() / 3);
    while stride > 4 {
        let start = data.len() - stride * stride / 4;
        let end = data.len();
        data.resize(end + stride * stride / 16, 0);
        let (source, dest) = data.split_at_mut(end);
        let mut pixels = dest.as_chunks_mut::<4>().0.iter_mut();
        for rows in source[start..].chunks_exact(2 * stride) {
            let (top, bottom) = rows.split_at(stride);
            for (a, b) in top.as_chunks::<8>().0.iter().zip(bottom.as_chunks::<8>().0) {
                let pixel = pixels.next().unwrap();
                for c in 0..4 {
                    let samples = [a[c], a[c + 4], b[c], b[c + 4]];
                    pixel[c] = if srgb && c < 3 {
                        let sum = samples.map(|v| linear[v as usize]).iter().sum::<f32>();
                        (Srgba::gamma_function_inverse(sum * 0.25) * 255.0).round() as u8
                    } else {
                        ((samples.map(u16::from).iter().sum::<u16>() + 2) / 4) as u8
                    };
                }
            }
        }
        desc.mip_level_count += 1;
        stride /= 2;
    }
    image
        .sampler
        .get_or_init_descriptor()
        .set_anisotropic_filter(8);
}

fn spawn_forest(
    mut commands: Commands,
    forest: Res<Forest>,
    files: Res<Assets<Gltf>>,
    server: Res<AssetServer>,
    materials: Res<Assets<bevy::gltf::GltfMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    #[cfg(target_arch = "wasm32")]
    if server.load_state(&forest.0).is_failed()
        || server
            .recursive_dependency_load_state(&forest.0)
            .is_failed()
    {
        let doc = web_sys::window().unwrap().document().unwrap();
        if let Some(message) = doc.get_element_by_id("status") {
            message.set_text_content(Some("接続を確認して再読み込みしてください。"));
        }
        return;
    }
    if server.is_loaded_with_dependencies(&forest.0)
        && let Some(file) = files.get(&forest.0)
    {
        for handle in &file.materials {
            let material = materials.get(handle).unwrap();
            if material.alpha_mode != AlphaMode::Opaque {
                continue;
            }
            for map in [
                &material.base_color_texture,
                &material.normal_map_texture,
                &material.metallic_roughness_texture,
            ]
            .into_iter()
            .flatten()
            {
                filter_map(&mut images.get_mut(map).unwrap());
            }
        }
        commands.spawn(WorldAssetRoot(file.scenes[0].clone()));
    }
}

#[derive(Component)]
struct Whitewater(Vec<[f32; 3]>);

fn animate_whitewater(
    time: Res<Time>,
    spray: Single<(&Whitewater, &Mesh3d)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (rest, handle) = *spray;
    let mut mesh = meshes.get_mut(handle.id()).unwrap();
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(vertices)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    else {
        return;
    };
    // Each GLB particle is an octahedron, with its top and bottom vertices last.
    for (i, (src, dst)) in rest
        .0
        .chunks_exact(6)
        .zip(vertices.chunks_exact_mut(6))
        .enumerate()
    {
        let center = (Vec3::from(src[4]) + Vec3::from(src[5])) * 0.5;
        let seed = i as f32;
        let phase = (seed * 0.618034).fract();
        let spread = (seed * 0.414214).fract();
        let airborne = center.z < -4. && src[4][1] - src[5][1] > (src[0][0] - src[2][0]) * 0.75;
        let lifetime = if airborne {
            0.42 + 0.4 * spread
        } else {
            0.88 + 0.55 * spread
        };
        let t = (time.elapsed_secs() / lifetime + phase).fract();
        let fade = (t * 9.).min(1.).min((1. - t) * 5.);
        let (offset, scale) = if airborne {
            let pool = if center.y > 3.6 {
                3.79
            } else if center.y > 2. {
                2.38
            } else {
                0.04
            };
            let y = pool + 4.905 * lifetime * lifetime * t * (1. - t);
            let drift = Vec3::new(phase - 0.5, 0., 0.45 + spread * 0.4) * (t - 0.25);
            (
                drift.with_y(y - center.y),
                Vec3::new(1.45, 1.5 + 3. * (2. * t - 1.).abs(), 1.45),
            )
        } else {
            (
                Vec3::new((spread - 0.5) * 0.22, 0., 0.55) * (t - 0.5),
                Vec3::ONE,
            )
        };
        for (v, out) in src.iter().zip(dst) {
            *out = (center + offset + (Vec3::from(*v) - center) * scale * fade).to_array();
        }
    }
}

fn prepare(
    mut commands: Commands,
    mut players: Query<(Entity, &mut AnimationPlayer), Added<AnimationPlayer>>,
    forest: Res<Forest>,
    files: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    parts: Query<(Entity, &GltfMeshName, &Mesh3d, &GlobalTransform), Added<GltfMeshName>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if parts.is_empty() {
        return;
    }
    let file = files.get(&forest.0).unwrap();
    let (graph, index) = AnimationGraph::from_clip(file.animations[0].clone());
    let graph = graphs.add(graph);
    for (entity, mut player) in &mut players {
        player.play(index).repeat();
        commands
            .entity(entity)
            .insert(AnimationGraphHandle(graph.clone()));
    }
    let mut cache = HashMap::new();
    for (entity, name, mesh, global) in &parts {
        let name = name.0.as_str();
        if name.starts_with("Falls") {
            let source = meshes.get(mesh).unwrap();
            let rest = source
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap()
                .to_vec();
            let mut spray = Mesh::new(source.primitive_topology(), default())
                .with_inserted_indices(source.indices().unwrap().clone());
            for (key, values) in source.attributes() {
                spray.insert_attribute(*key, values.clone());
            }
            commands
                .entity(entity)
                .remove::<bevy::mesh::morph::MeshMorphWeights>()
                .insert((Mesh3d(meshes.add(spray)), Whitewater(rest), NotShadowCaster));
            continue;
        }
        if (name.starts_with("fern") && global.scale().max_element() < 1.5)
            || ["River •", "Meadow", "Moss on"]
                .iter()
                .any(|s| name.starts_with(s))
        {
            commands.entity(entity).insert(NotShadowCaster);
            continue;
        }
        if ![
            "Kokedama",
            "Inset",
            "Old cypress",
            "rock_",
            "River stone",
            "Velvet",
            "Polished",
            "Low table",
            "Stool",
            "pine_roots",
        ]
        .iter()
        .any(|s| name.starts_with(s))
            && !name.contains("bole")
            && !name.contains("fork")
            && !name.contains("buttresses")
        {
            continue;
        }
        let shape = cache.entry(mesh.id()).or_insert_with(|| {
            let mesh = meshes.get(mesh).unwrap();
            let vertices = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap()
                .iter()
                .copied()
                .map(Vec3::from)
                .collect();
            let indices: Vec<_> = mesh.indices().unwrap().iter().map(|i| i as u32).collect();
            let (triangles, remainder) = indices.as_chunks::<3>();
            assert!(remainder.is_empty());
            Collider::trimesh_with_flags(
                vertices,
                triangles.to_vec(),
                TriMeshFlags::FIX_INTERNAL_EDGES_TWO_SIDED,
            )
            .unwrap()
        });
        commands.spawn((shape.clone(), global.compute_transform()));
    }
    commands.spawn((
        Transform::from_translation(SPAWN),
        Collider::capsule_y(0.55, 0.27),
        KinematicCharacterController {
            offset: CharacterLength::Absolute(0.015),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(0.32),
                min_width: CharacterLength::Absolute(0.29),
                include_dynamic_bodies: false,
            }),
            snap_to_ground: Some(CharacterLength::Absolute(0.32)),
            ..default()
        },
    ));
}

fn reset(t: &mut Transform, w: &mut Walk) {
    t.translation = SPAWN;
    *w = Walk {
        active: w.active,
        sprint: w.sprint,
        ..default()
    };
}

fn walk(
    time: Res<Time>,
    mut w: ResMut<Walk>,
    mut player: Single<(
        &mut Transform,
        &mut KinematicCharacterController,
        Option<&KinematicCharacterControllerOutput>,
    )>,
) {
    let (t, controller, result) = &mut *player;
    let dt = time.delta_secs().min(0.05);
    let velocity = w.velocity;
    if let Some(position) = &mut w.flight {
        *position += velocity * dt;
        controller.translation = None;
        return;
    }
    if !t.translation.is_finite() || t.translation.y < -2. {
        reset(t, &mut w);
    }
    if w.velocity.y <= 0. && result.is_some_and(|r| r.grounded) {
        w.velocity.y = 0.;
    }
    w.velocity.y = (w.velocity.y - 18. * dt).max(-12.);
    let mut delta = w.velocity * dt;
    let p = t.translation + delta;
    let planar = Vec2::new(
        p.x / 21.55,
        (-p.z - 0.75) / if p.z > -0.75 { 17.68 } else { 23.6 },
    );
    let a = planar.to_angle();
    let edge = 1.
        + 0.023 * (5. * a + 0.8).sin()
        + 0.018 * (9. * a).cos()
        + 0.014 * (17. * a).sin()
        + 0.009 * (31. * a).sin();
    if planar.length() > edge - 0.035 {
        delta.x = 0.;
        delta.z = 0.;
    }
    controller.translation = Some(delta);
}

fn spray_density() -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let mut density = Vec::with_capacity(32 * 32 * 32);
    for z in 0..32 {
        for y in 0..32 {
            for x in 0..32 {
                let p = Vec3::new(x as f32, y as f32, z as f32) / 15.5 - 1.;
                let drift =
                    0.13 * (9. * p.x + 3. * p.z).sin() + 0.08 * (14. * p.z + 6. * p.y).cos();
                let radius = p + Vec3::Y * drift;
                density.push((255. * (1. - radius.length_squared()).max(0.).powi(2)) as u8);
            }
        }
    }
    Image::new(
        Extent3d {
            width: 32,
            height: 32,
            depth_or_array_layers: 32,
        },
        TextureDimension::D3,
        density,
        TextureFormat::R8Unorm,
        default(),
    )
}

fn forest_rim(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    parts: Query<(&GltfMeshName, &Mesh3d, &MeshMaterial3d<StandardMaterial>), Added<GltfMeshName>>,
) {
    if parts.is_empty() {
        return;
    }
    let trees = ["Hinoki", "Sugi"].map(|species| {
        ["bole", "sprays"].map(|part| {
            let key = format!("{species} • {part}");
            let (_, mesh, material) = parts.iter().find(|(name, ..)| name.0 == key).unwrap();
            (mesh.clone(), material.clone())
        })
    });
    use bevy::{
        asset::RenderAssetUsages, mesh::Indices, render::render_resource::PrimitiveTopology,
    };
    use std::f32::consts::TAU;

    let mut seed = 731_u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as f32 / u32::MAX as f32
    };
    let mut vertices = Vec::new();
    let mut colors = Vec::new();
    let mut triangles = Vec::new();
    let mut add = |p: Vec3, value: f32| {
        let index = vertices.len() as u32;
        vertices.push(p.to_array());
        colors.push([0.055 * value, 0.13 * value, 0.079 * value, 1.0]);
        index
    };
    for (layer, (radius, count)) in [(29., 38), (41., 52), (57., 0)].into_iter().enumerate() {
        let phase = layer as f32 * 2.1;
        let mut previous = None;
        let mut first = (0, 0);
        for i in 0..=512 {
            let a = TAU * i as f32 / 512.;
            let outward = Vec3::new(a.cos(), 0., a.sin());
            let height = 4.
                + 4.8 * layer as f32
                + 2.6 * (a * 5. + phase).sin()
                + 1.6 * (a * 11. - phase).cos()
                + 0.72 * (a * 27.).sin()
                + random();
            let crest = outward * (radius + 1.4 * (a * 6. + phase).cos()) + Vec3::Y * height;
            let edge = if i == 512 {
                first
            } else {
                (
                    add(outward * (radius - 6.) - Vec3::Y * 4., 0.09),
                    add(crest, 0.38 + random() * 0.44),
                )
            };
            if let Some((lo, hi)) = previous {
                triangles.extend([lo, edge.0, hi, edge.0, edge.1, hi]);
            } else {
                first = edge;
            }
            previous = Some(edge);
            if i == 512 {
                break;
            }
            if (i + 1) * count / 512 == i * count / 512 {
                continue;
            }
            let width = 1.1 + random() * 0.65;
            let transform = Transform::from_translation(crest - Vec3::Y * 1.4 - outward * random())
                .with_rotation(Quat::from_rotation_y(random() * TAU))
                .with_scale(Vec3::new(width, 0.9 + random() * 0.85, width));
            let tree = &trees[usize::from(random() < 0.32)];
            for part in tree {
                commands.spawn((part.clone(), transform));
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(triangles));
    mesh.compute_smooth_normals();
    commands.spawn((
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StandardMaterial {
            perceptual_roughness: 1.,
            cull_mode: None,
            ..default()
        })),
        NotShadowCaster,
    ));
}

fn forest_shadows(
    map: Res<DirectionalLightShadowMap>,
    sun: Single<(&GlobalTransform, &mut Cascades), With<DirectionalLight>>,
) {
    let (transform, mut shadows) = sun.into_inner();
    // Cover the forest and rim crowns in light space, independent of camera position.
    let rotation = transform.rotation();
    let origin = Vec3::Y * 12. + rotation * Vec3::Z * 64.;
    let world_from_cascade = Mat4::from_rotation_translation(rotation, origin);
    let half = 52.;
    let clip_from_cascade = Mat4::orthographic_rh(-half, half, -half, half, 128., 0.);
    let cascade = Cascade {
        world_from_cascade,
        clip_from_cascade,
        clip_from_world: clip_from_cascade * world_from_cascade.inverse(),
        texel_size: 2. * half / map.size as f32,
    };
    for view in shadows.cascades.values_mut() {
        view[0] = cascade.clone();
    }
}

fn view(
    mut commands: Commands,
    mut shaders: ResMut<Assets<Shader>>,
    mut images: ResMut<Assets<Image>>,
) {
    shaders
        .insert(RIVER_SHADER.id(), Shader::from_wesl(WATER, "water.wesl"))
        .unwrap();
    shaders
        .insert(MOSS_SHADER.id(), Shader::from_wesl(MOSS, "moss.wesl"))
        .unwrap();
    let balanced = std::env::var("MOSS_QUALITY").as_deref() == Ok("balanced");
    let mist = images.add(spray_density());
    for (center, width) in [
        (Vec3::new(-2.52, 0.54, -6.14), 7.4),
        (Vec3::new(-2.26, 2.91, -8.83), 5.5),
        (Vec3::new(-0.18, 4.53, -11.46), 5.8),
    ] {
        commands.spawn((
            FogVolume {
                density_texture: Some(mist.clone()),
                density_factor: 0.32,
                light_tint: Color::srgb(0.82, 0.93, 1.),
                scattering_asymmetry: 0.16,
                light_intensity: 1.25,
                ..default()
            },
            Transform::from_translation(center).with_scale(Vec3::new(width, 2.38, 3.96)),
        ));
    }
    commands.spawn((
        FogVolume {
            density_factor: 0.003,
            light_intensity: 0.97,
            ..default()
        },
        Transform::from_xyz(0., 9., -2.).with_scale(Vec3::new(48., 24., 44.)),
    ));
    let sky = Color::srgb(0.57, 0.72, 0.74);
    commands.insert_resource(ClearColor(sky));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.9, 0.96, 1.),
        brightness: 710.,
        ..default()
    });
    commands.insert_resource(DirectionalLightShadowMap {
        size: if balanced { 4096 } else { 8192 },
    });
    let perspective = PerspectiveProjection {
        fov: 68_f32.to_radians(),
        ..default()
    };
    commands.spawn((
        DirectionalLight {
            illuminance: 12000.,
            color: Color::srgb(1., 0.94, 0.84),
            shadow_maps_enabled: true,
            ..default()
        },
        VolumetricLight,
        CascadeShadowConfigBuilder {
            num_cascades: 1,
            maximum_distance: perspective.far,
            ..default()
        }
        .build(),
        Transform::default().looking_to(Vec3::new(-0.69, -1., -0.38), Vec3::Y),
    ));
    use bevy::render::view::{ColorGrading, ColorGradingSection};
    let mut camera = commands.spawn((
        Camera3d::default(),
        Projection::Perspective(perspective),
        ColorGrading {
            midtones: ColorGradingSection {
                contrast: 1.075,
                saturation: 1.025,
                ..default()
            },
            highlights: ColorGradingSection {
                saturation: 0.94,
                gain: 0.94,
                ..default()
            },
            ..default()
        },
        IsDefaultUiCamera,
        bevy::camera::ShadowLodOrigin,
        bevy::camera::Hdr,
        bevy::pbr::ScreenSpaceTransmission::default(),
        bevy::core_pipeline::prepass::DepthPrepass,
        Msaa::Off,
        bevy::anti_alias::fxaa::Fxaa::default(),
        VolumetricFog {
            step_count: if balanced { 10 } else { 20 },
            ambient_intensity: 0.,
            ..default()
        },
        DistanceFog {
            color: sky,
            falloff: FogFalloff::Linear {
                start: 60.,
                end: 145.,
            },
            ..default()
        },
    ));
    if !balanced {
        camera.insert(bevy::pbr::ScreenSpaceAmbientOcclusion {
            quality_level: bevy::pbr::ScreenSpaceAmbientOcclusionQualityLevel::Medium,
            radius: 0.51,
            ..default()
        });
    }
    commands.spawn((
        Text::new("Loading…"),
        TextFont {
            font_size: FontSize::Px(18.),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(24),
            bottom: px(24),
            padding: UiRect::axes(px(20), px(14)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.025, 0.07, 0.055, 0.86)),
    ));
}

#[cfg(not(target_arch = "wasm32"))]
fn pointer(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Single<&Window>,
    mut cursor: Single<&mut CursorOptions>,
    mut w: ResMut<Walk>,
    _player: Single<&KinematicCharacterController>,
) {
    let active = window.focused
        && !keys.just_pressed(KeyCode::Escape)
        && (w.active || mouse.just_pressed(MouseButton::Left));
    if active != w.active {
        w.active = active;
        cursor.visible = !active;
        cursor.grab_mode = if active {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
    }
}

#[cfg(target_arch = "wasm32")]
fn pointer(mut w: ResMut<Walk>, player: Single<Ref<KinematicCharacterController>>) {
    let doc = web_sys::window().unwrap().document().unwrap();
    if player.is_added() {
        doc.document_element().unwrap().set_class_name("ready");
    }
    w.active = doc.pointer_lock_element().is_some();
}

fn overlay(
    w: Res<Walk>,
    mut label: Single<&mut Text>,
    _player: Single<&KinematicCharacterController>,
) {
    let mode = match (w.active, w.flight.is_some()) {
        (true, false) => "Walk   |   F4 Spectator",
        (true, true) => "Spectator   |   F4 Walk",
        (false, false) => {
            "Walk   |   Click to play   /   WASD Move   Space Jump   Shift Run   F4 Spectator   R Reset   Esc Pause"
        }
        (false, true) => {
            "Spectator   |   Click to play   /   WASD Fly   Space Up   Shift Down   Wheel Speed   F4 Walk   R Reset   Esc Pause"
        }
    };
    if label.0 != mode {
        label.0 = mode.into();
    }
}

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    ground: Query<&KinematicCharacterControllerOutput, With<KinematicCharacterController>>,
    mut w: ResMut<Walk>,
    mut player: Single<&mut Transform, With<KinematicCharacterController>>,
) {
    use KeyCode::*;
    if !w.active {
        if w.flight.is_some() {
            w.velocity.y = 0.;
        }
        w.velocity.x = 0.;
        w.velocity.z = 0.;
        return;
    }
    w.yaw -= motion.delta.x * 0.002;
    w.pitch = (w.pitch - motion.delta.y * 0.002).clamp(-1.48, 1.48);
    if keys.just_pressed(KeyR) {
        reset(&mut player, &mut w);
        return;
    }
    if keys.just_pressed(F4) {
        if w.flight.is_some() {
            reset(&mut player, &mut w);
        } else {
            w.flight = Some(player.translation);
            w.velocity = Vec3::ZERO;
        }
        return;
    }
    let axis = |a, b| f32::from(keys.pressed(a)) - f32::from(keys.pressed(b));
    let shift = keys.pressed(ShiftLeft) || keys.pressed(ShiftRight);
    if w.flight.is_some() {
        w.speed = (w.speed * 1.25_f32.powf(scroll.delta.y.clamp(-1., 1.))).clamp(1., 32.);
        let direction = Quat::from_euler(EulerRot::YXZ, w.yaw, w.pitch, 0.)
            * Vec3::new(axis(KeyD, KeyA), 0., axis(KeyS, KeyW))
            + Vec3::Y * (f32::from(keys.pressed(Space)) - f32::from(shift));
        w.velocity = direction.normalize_or_zero() * w.speed;
        return;
    }
    if keys.just_pressed(Space) && ground.single().is_ok_and(|r| r.grounded) && w.velocity.y <= 0. {
        w.velocity.y = 6.4;
    }
    let speed = if shift { w.sprint } else { 2.4 };
    let v = Quat::from_rotation_y(w.yaw)
        * Vec3::new(axis(KeyD, KeyA), 0., axis(KeyS, KeyW)).normalize_or_zero()
        * speed;
    w.velocity.x = v.x;
    w.velocity.z = v.z;
}

fn follow(
    w: Res<Walk>,
    player: Single<&Transform, With<KinematicCharacterController>>,
    mut camera: Single<&mut Transform, (With<Camera3d>, Without<KinematicCharacterController>)>,
) {
    camera.translation = w.flight.unwrap_or(player.translation) + Vec3::Y * 0.73;
    camera.rotation = Quat::from_euler(EulerRot::YXZ, w.yaw, w.pitch, 0.);
}

const WATER: &str = r"
import bevy_pbr::{
    prepass::utils::prepass_depth,
    render::{
        forward_io::{VertexOutput, FragmentOutput},
        mesh_view_bindings::{globals, view_transmission_texture, view_transmission_sampler},
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
        view_transformations::{depth_ndc_to_view_z, position_world_to_ndc, ndc_to_frag_coord, ndc_to_uv},
    },
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> speed: f32;

fn random_cell(p: vec2f) -> f32 {
    let q = fract(vec3f(p.xyx) * vec3f(0.1031, 0.1030, 0.0973));
    let h = q + dot(q, q.yzx + 33.33);
    return fract((h.x + h.y) * h.z);
}

fn current_noise(p: vec2f) -> f32 {
    let cell = floor(p);
    let f = smoothstep(vec2f(0.0), vec2f(1.0), fract(p));
    return mix(mix(random_cell(cell), random_cell(cell + vec2f(1.0, 0.0)), f.x),
        mix(random_cell(cell + vec2f(0.0, 1.0)), random_cell(cell + vec2f(1.0)), f.x), f.y);
}

fn reflection(origin: vec3f, ray: vec3f) -> vec3f {
    let sky = mix(vec3f(0.026, 0.06, 0.044), vec3f(0.74, 0.91, 1.08), smoothstep(0.1, 0.95, ray.y));
    for (var i = 1; i <= 12; i++) {
        let p = position_world_to_ndc(origin + ray * (0.075 * f32(i * i)));
        if (p.z <= 0.0 || any(abs(p.xy) >= vec2f(1.0))) { break; }
        let scene = prepass_depth(vec4f(ndc_to_frag_coord(p.xy), 0.0, 0.0), 0u);
        let gap = depth_ndc_to_view_z(scene) - depth_ndc_to_view_z(p.z);
        if (gap > 0.0 && gap < 0.15 * f32(i)) {
            let hit = textureSampleLevel(view_transmission_texture, view_transmission_sampler, ndc_to_uv(p.xy), 0.0).rgb;
            return mix(hit, sky, smoothstep(0.78, 1.0, max(abs(p.x), abs(p.y))));
        }
    }
    return sky;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    // The river mesh offsets the waterfall UVs by 16 repeats, including the horizontal lip.
    let fall = 1.0 - step(-10.0, in.uv.y);
    let flow = globals.time * speed;
    var layer = in;
    layer.uv = in.uv * vec2f(1.0 + fall * 0.48, 1.0 - fall * 0.42) - vec2f(0.0, flow * (1.0 + 3.0 * fall));
    var water = pbr_input_from_standard_material(layer, front);
    layer.uv = in.uv * vec2f(2.37, 1.83) - vec2f(0.025 * globals.time, flow * (4.0 + fall * 7.0));
    let fine = pbr_input_from_standard_material(layer, front);
    let surface = normalize(water.world_normal);
    water.N = normalize(mix(surface, mix(water.N, fine.N, 0.32 + fall * 0.29), 0.78));
    let bed = prepass_depth(in.position, 0u);
    let depth = clamp(depth_ndc_to_view_z(in.position.z) - depth_ndc_to_view_z(bed), 0.0, 3.0);
    let turbulence = length(fine.N - surface);
    let shore = (1.0 - smoothstep(0.018, 0.105, depth)) * smoothstep(0.08, 0.32, turbulence);
    let bubbles = smoothstep(0.04, 0.31, length(fine.N - water.N));
    let drift = in.uv - vec2f(0.0, flow * mix(1.0, 7.5, fall));
    let eddy = current_noise(drift * vec2f(10.0, 6.0) + 0.41 * fine.N.xz);
    let froth = current_noise(drift * vec2f(41.0, 28.0) + vec2f(eddy * 2.0, -flow));
    let breakup = smoothstep(0.22, 0.84, 0.48 * eddy + 0.35 * froth + 0.17 * bubbles);
    let wake = smoothstep(0.082, 0.58, in.color.r) * (0.13 + 0.83 * breakup);
    let wet_edge = smoothstep(0.0, 0.027, depth);
    let streak = 0.5 + 0.5 * sin(62.0 * in.uv.x + 3.0 * sin(19.0 * in.uv.x + layer.uv.y) + 3.0 * fine.N.x);
    let jet = smoothstep(0.15, 0.85, 0.45 * streak + 0.55 * bubbles + 0.2 * in.color.r);
    let foam = saturate(mix((shore * 0.29 * breakup + wake) * wet_edge, 0.13 + 0.19 * bubbles + 0.25 * jet + 0.18 * wake + 0.24 * breakup, fall));
    let tint = mix(vec3f(0.53, 0.85, 0.78), vec3f(0.002, 0.039, 0.041), 1.0 - exp(-5.1 * depth));
    let body = mix(tint, in.color.rgb, fall * 0.8);
    water.material.base_color = vec4f(mix(body, vec3f(0.54, 0.74, 0.79), foam), 1.0);
    water.material.specular_transmission = (1.0 - foam) * mix(0.96, 0.32, smoothstep(0.0, 1.42, depth)) * (1.0 - fall * 0.59);
    water.material.thickness = min(0.32, depth * 0.46);
    water.material.perceptual_roughness = 0.0;
    let lit = apply_pbr_lighting(water);
    let fresnel = 0.021 + 0.979 * pow(1.0 - saturate(dot(water.N, water.V)), 5.0);
    let reflected = reflection(in.world_position.xyz, reflect(-water.V, water.N));
    let scatter = foam * vec3f(0.085, 0.13, 0.145) * (0.35 + 0.65 * fall);
    let river = lit.rgb * mix(0.77, 1.0, smoothstep(0.0, 0.068, depth)) + scatter + vec3f(0.0, 0.012, 0.016) * (1.0 - exp(-depth));
    let veil = lit.rgb * vec3f(0.46, 0.57, 0.65) + scatter + vec3f(0.20, 0.26, 0.29) * jet;
    let color = mix(mix(river, veil, fall), reflected, min(1.0, fresnel * 1.21) * (1.0 - foam) * (1.0 - fall));
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(water, vec4f(color, mix(1.0, saturate(in.color.a * (0.8 + 0.23 * jet + 0.21 * breakup)), fall)));
    return out;
}
";

const MOSS: &str = r"
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, calculate_tbn_mikktspace, main_pass_post_lighting_processing},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var moss_color: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var moss_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var moss_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var moss_roughness: texture_2d<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var surface = pbr_input_from_standard_material(in, front);
    let uv = in.uv * 2.6;
    let moss = textureSample(moss_color, moss_sampler, uv).rgb;
    let grain = textureSample(moss_color, moss_sampler, uv * 0.32).rgb;
    let normal = textureSample(moss_normal, moss_sampler, uv).xyz * 2.0 - 1.0;
    let roughness = textureSample(moss_roughness, moss_sampler, uv).g;
    let tint = in.color.g - 0.94 * in.color.r - 0.47 * in.color.b;
    let growth = smoothstep(0.01, 0.24, tint + 0.055 * in.world_normal.y + 0.47 * (grain.g - 0.19) + 0.24 * (moss.g - 0.19));
    let base = surface.material.base_color.rgb;
    let pigment = vec3f(0.225, 0.47, 0.102) * moss * (0.46 + 1.7 * grain.g);
    surface.material.base_color = vec4f(mix(base, pigment, growth * 0.86), 1.0);
    surface.material.perceptual_roughness = mix(surface.material.perceptual_roughness, roughness, growth);
    let basis = calculate_tbn_mikktspace(surface.world_normal, in.world_tangent);
    surface.N = normalize(surface.N + basis * vec3f(normal.xy, 0.0) * (growth * 0.65));
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(surface, apply_pbr_lighting(surface));
    return out;
}
";
