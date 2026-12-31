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

const SPAWN: Vec3 = Vec3::new(-5.28, 1.34, 6.1);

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
            yaw: -0.365,
            pitch: 0.164,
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
        .add_plugins(MaterialPlugin::<sky::Cloud>::default())
        .add_plugins(MaterialPlugin::<MossySurface>::default())
        .add_plugins(MaterialPlugin::<PigmentedSurface>::default())
        .init_resource::<Background>()
        .add_systems(Update, (shade_river, shade_moss, shade_palette))
        .add_systems(
            Update,
            (
                sky::cycle,
                sky::apply.run_if(resource_changed::<Background>),
                sky::tag,
                sky::local_clouds.run_if(resource_changed::<Background>),
            )
                .chain()
                .before(overlay),
        )
        .add_plugins(forest)
        .add_systems(Startup, (view, sky::register))
        .add_systems(
            PostUpdate,
            forest_shadows
                .after(SimulationLightSystems::UpdateDirectionalLightCascades)
                .before(SimulationLightSystems::UpdateLightFrusta),
        )
        .add_systems(Update, (pointer, controls, walk, overlay).chain())
        .add_systems(
            PostUpdate,
            follow
                .after(PhysicsSet::Writeback)
                .before(TransformSystems::Propagate),
        );
    #[cfg(not(target_arch = "wasm32"))]
    if smoke {
        match std::env::var("MOSS_BACKGROUND").as_deref() {
            Ok("space") => {
                app.insert_resource(Background::Space);
            }
            Ok("clouds") => {
                app.insert_resource(Background::Clouds);
            }
            _ => {}
        }
        app.add_systems(
            PostUpdate,
            smoke::capture
                .after(follow)
                .before(TransformSystems::Propagate),
        );
    }
    app.run();
}

mod sky;
#[cfg(not(target_arch = "wasm32"))]
mod smoke;
use sky::Background;
#[cfg(test)]
mod tests;

#[derive(Asset, AsBindGroup, Reflect, Clone)]
struct Current {
    #[uniform(100)]
    reflection: Vec4,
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
    background: Res<Background>,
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
                extension: Current {
                    reflection: background.reflection(),
                },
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
            0.31 + 0.34 * spread
        } else {
            0.88 + 0.55 * spread
        };
        let t = (time.elapsed_secs() / lifetime + phase).fract();
        let fade = (t * 9.).min(1.).min((1. - t) * 5.);
        let (offset, scale) = if airborne {
            let pool = if center.y > 3.6 {
                4.78
            } else if center.y > 2. {
                2.63
            } else {
                -0.05
            } - center.z * 0.004;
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
            "dead_tree_trunk",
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

const SUN_DIRECTION: Vec3 = Vec3::new(0.78, -1.33, -1.12);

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

fn forest_shadows(
    map: Res<DirectionalLightShadowMap>,
    sun: Single<(&GlobalTransform, &mut Cascades), With<DirectionalLight>>,
) {
    let (transform, mut shadows) = sun.into_inner();
    // Cover the forest and rim crowns in light space, independent of camera position.
    let rotation = transform.rotation();
    let origin = Vec3::Y * 12. + rotation * Vec3::new(0., 2., 64.);
    let world_from_cascade = Mat4::from_rotation_translation(rotation, origin);
    let half = 52.;
    let clip_from_cascade = bevy::math::proj::orthographic(-half, half, -half, half, 128., 0.);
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
    shaders
        .insert(
            PALETTE_SHADER.id(),
            Shader::from_wesl(PALETTE, "palette.wesl"),
        )
        .unwrap();
    let balanced = std::env::var("MOSS_QUALITY").as_deref() == Ok("balanced");
    let mist = images.add(spray_density());
    for (center, width) in [
        (Vec3::new(-2.52, 0.54, -6.14), 7.4),
        (Vec3::new(-2.26, 3.21, -8.83), 5.5),
        (Vec3::new(-0.72, 5.59, -11.46), 5.8),
    ] {
        commands.spawn((
            FogVolume {
                density_texture: Some(mist.clone()),
                density_factor: 0.61,
                light_tint: Color::srgb(0.82, 0.93, 1.),
                scattering_asymmetry: 0.16,
                light_intensity: 1.54,
                ..default()
            },
            Transform::from_translation(center).with_scale(Vec3::new(width, 2.38, 3.96)),
        ));
    }
    commands.spawn((
        FogVolume {
            density_texture: Some(mist),
            density_factor: 0.049,
            light_tint: Color::srgb(1., 0.91, 0.73),
            scattering_asymmetry: 0.2,
            light_intensity: 1.15,
            ..default()
        },
        Transform::from_xyz(0., 7., -8.).with_scale(Vec3::new(15., 19., 12.)),
    ));
    let lighting = Background::Forest.lighting();
    let sky = lighting.fog;
    commands.insert_resource(ClearColor(sky));
    commands.insert_resource(GlobalAmbientLight {
        color: lighting.ambient,
        brightness: lighting.fill,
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
            illuminance: lighting.lux,
            color: lighting.sun,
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
        Transform::default().looking_to(SUN_DIRECTION, Vec3::Y),
    ));
    use bevy::render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection, Tonemapping};
    let mut camera = commands.spawn((
        Camera3d::default(),
        Projection::Perspective(perspective),
        Tonemapping::AcesFitted,
        ColorGrading {
            global: ColorGradingGlobal {
                exposure: 0.49,
                post_saturation: 1.08,
                ..default()
            },
            shadows: ColorGradingSection {
                saturation: 1.0,
                contrast: 1.0,
                gain: 1.08,
                ..default()
            },
            midtones: ColorGradingSection {
                contrast: 1.0,
                saturation: 1.02,
                ..default()
            },
            highlights: ColorGradingSection {
                saturation: 1.02,
                gain: 0.95,
                ..default()
            },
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
    camera.insert(bevy::light::Skybox {
        image: Some(images.add(sky::morning_sky())),
        brightness: lighting.brightness,
        ..default()
    });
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
    background: Res<Background>,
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
    if background.is_changed()
        || !label
            .0
            .strip_prefix(mode)
            .is_some_and(|suffix| suffix.starts_with("   |   B "))
    {
        label.0 = format!("{mode}   |   B {:?}", *background);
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

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> reflected_sky: vec4f;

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
    let sky = mix(vec3f(0.026, 0.06, 0.044) * reflected_sky.w, reflected_sky.rgb, smoothstep(0.1, 0.95, ray.y));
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
    let flow = globals.time * 0.17;
    var layer = in;
    layer.uv = in.uv * vec2f(1.0 + fall * 0.48, 1.0 - fall * 0.42) - vec2f(0.0, flow * (1.0 + 3.0 * fall));
    var water = pbr_input_from_standard_material(layer, front);
    layer.uv = in.uv * vec2f(2.37, 1.83) - vec2f(0.025 * globals.time, flow * (4.0 + fall * 7.0));
    let fine = pbr_input_from_standard_material(layer, front);
    let surface = normalize(water.world_normal);
    water.N = normalize(mix(surface, mix(water.N, fine.N, 0.32 + fall * 0.29), 0.36 + 0.42 * fall));
    let bed = prepass_depth(in.position, 0u);
    let depth = clamp(depth_ndc_to_view_z(in.position.z) - depth_ndc_to_view_z(bed), 0.0, 3.0);
    let turbulence = length(fine.N - surface);
    let shore = (1.0 - smoothstep(0.018, 0.105, depth)) * smoothstep(0.08, 0.32, turbulence);
    let bubbles = smoothstep(0.04, 0.31, length(fine.N - water.N));
    let drift = in.uv - vec2f(0.0, flow * mix(1.0, 7.5, fall));
    let eddy = current_noise(drift * vec2f(10.0, 6.0) + 0.41 * fine.N.xz);
    let froth = current_noise(drift * vec2f(41.0, 28.0) + vec2f(eddy * 2.0, -flow));
    let breakup = smoothstep(0.22, 0.84, 0.48 * eddy + 0.35 * froth + 0.17 * bubbles);
    let wake = smoothstep(0.145, 0.57, in.color.r) * (0.26 + 0.92 * breakup);
    let wet_edge = smoothstep(0.0, 0.027, depth);
    let streak = 0.5 + 0.5 * sin(62.0 * in.uv.x + 3.0 * sin(19.0 * in.uv.x + layer.uv.y) + 3.0 * fine.N.x);
    let jet = smoothstep(0.15, 0.85, 0.45 * streak + 0.55 * bubbles + 0.2 * in.color.r);
    let foam = saturate(mix((shore * 0.29 * breakup + wake) * wet_edge, 0.045 + 0.12 * bubbles + 0.16 * jet + 0.37 * wake + 0.15 * breakup, fall));
    let vertical = depth * max(0.14, abs(water.V.y));
    let absorption = 1.0 - exp(-1.95 * vertical);
    let tint = mix(in.color.rgb, vec3f(0.002, 0.168, 0.117), absorption);
    let body = mix(tint, in.color.rgb, fall);
    water.material.base_color = vec4f(mix(body, vec3f(0.62, 0.71, 0.69), foam), 1.0);
    water.material.specular_transmission = (1.0 - foam) * mix(0.99 - 0.39 * absorption, 0.29, fall);
    water.material.thickness = min(0.38, depth * 0.52);
    water.material.perceptual_roughness = 0.058 + 0.15 * fall + 0.31 * foam;
    let lit = apply_pbr_lighting(water);
    let fresnel = 0.021 + 0.979 * pow(1.0 - saturate(dot(water.N, water.V)), 5.0);
    let reflected = reflection(in.world_position.xyz, reflect(-water.V, water.N));
    let scatter = foam * vec3f(0.085, 0.13, 0.145) * (0.35 + 0.65 * fall);
    let uv = ndc_to_uv(position_world_to_ndc(in.world_position.xyz).xy);
    let offset = water.N.xz * min(0.018, vertical * 0.052);
    let stones = textureSampleLevel(view_transmission_texture, view_transmission_sampler, uv + offset, 0.0).rgb;
    let clear = (1.0 - smoothstep(0.05, 0.94, vertical)) * (1.0 - foam);
    let filtered = mix(lit.rgb, stones, 0.64 * clear);
    let attenuation = mix(vec3f(1.0), vec3f(0.10, 0.96, 0.76), absorption);
    let river = filtered * attenuation + scatter + vec3f(0.001, 0.113, 0.094) * absorption;
    let aeration = saturate(0.52 * foam + 0.35 * jet * breakup + 0.21 * in.color.r);
    let sparkle = smoothstep(0.55, 0.92, froth * 0.67 + bubbles * 0.33);
    let veil = lit.rgb * 0.54 + scatter + vec3f(0.48, 0.59, 0.63) * aeration * (1.0 + 0.74 * sparkle);
    let glint = fresnel + (1.0 - fresnel) * absorption * 0.085;
    let color = mix(mix(river, veil, fall), reflected, glint * (1.0 - foam) * (1.0 - fall));
    let threads = current_noise(vec2f(78.0, 4.7) * drift + vec2f(1.86 * eddy, froth) + 0.43 * fine.N.xz);
    let strands = smoothstep(0.21, 0.79, jet * 0.28 + breakup * 0.29 + threads * 0.43);
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(water, vec4f(color, mix(1.0, saturate(in.color.a * (0.16 + 1.06 * strands)), fall)));
    return out;
}
";

#[derive(Asset, AsBindGroup, Reflect, Clone)]
struct Palette {
    #[uniform(100)]
    pigment: Vec4,
}

const PALETTE_SHADER: Handle<Shader> =
    bevy::asset::uuid_handle!("52f24b73-589b-4c43-a21c-1f91dbfb759d");
impl MaterialExtension for Palette {
    fn fragment_shader() -> ShaderRef {
        PALETTE_SHADER.into()
    }
}

type PigmentedSurface = ExtendedMaterial<StandardMaterial, Palette>;

fn shade_palette(
    mut commands: Commands,
    parts: Query<
        (
            Entity,
            &bevy::gltf::GltfMaterialName,
            &MeshMaterial3d<StandardMaterial>,
        ),
        Added<GltfMeshName>,
    >,
    mut cache: Local<HashMap<AssetId<StandardMaterial>, Handle<PigmentedSurface>>>,
    materials: Res<Assets<StandardMaterial>>,
    mut tinted: ResMut<Assets<PigmentedSurface>>,
) {
    for (entity, name, handle) in &parts {
        let (pigment, transmission) = match name.0.as_str() {
            "Leaves" => (Vec4::new(1.17, 1.04, 0.90, 0.13), 0.24),
            "Needles" => (Vec4::new(1.12, 1.09, 0.94, 0.10), 0.16),
            "fern_02" | "pine_sapling_small_twig" => (Vec4::new(1.19, 1.01, 0.88, 0.15), 0.26),
            "Moss" | "moss_01" => (Vec4::new(1.43, 0.87, 0.83, 0.7), 0.),
            "Loam" | "rock_moss_set_02" => (Vec4::new(1.30, 0.94, 0.90, 0.20), 0.),
            _ => continue,
        };
        let material = cache.entry(handle.id()).or_insert_with(|| {
            let mut base = materials.get(&handle.0).unwrap().clone();
            base.diffuse_transmission = transmission;
            tinted.add(PigmentedSurface {
                base,
                extension: Palette { pigment },
            })
        });
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(material.clone()));
    }
}

const PALETTE: &str = r"
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> pigment: vec4f;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, front);
    pbr.material.base_color = alpha_discard(pbr.material.flags, pbr.material.alpha_cutoff, pbr.material.base_color);
    let rgb = pbr.material.base_color.rgb;
    let green = smoothstep(-0.015, 0.08, rgb.g - rgb.r * 0.83) * smoothstep(0.0, 0.09, rgb.g - rgb.b);
    let rust = smoothstep(1.12, 1.65, rgb.r / max(rgb.g, 0.001));
    // Change pigment chroma in a perceptual domain; do not clip channels to
    // zero as a linear saturation extrapolation would do on already vivid leaves.
    let display = pow(max(rgb, vec3f(0.00001)), vec3f(1.0 / 2.2));
    let peak = max(display.r, max(display.g, display.b));
    let low = min(display.r, min(display.g, display.b));
    let sat = (peak - low) / max(peak, 0.0001);
    let cap = mix(0.76, 0.86, step(0.5, pigment.w));
    let desired = min(cap, sat * mix(pigment.x, 0.96, rust));
    let chroma = clamp(vec3f(peak) + (display - vec3f(peak)) * (desired / max(sat, 0.0001)), vec3f(0.0), vec3f(1.0));
    let moss = step(0.5, pigment.w);
    let olive = vec3f(peak * 0.73, peak, peak * 0.38);
    let painted = mix(chroma, olive, moss * 0.35);
    let chlorophyll = mix(painted, vec3f(max(painted.r, painted.g * 0.52), painted.g, painted.b), green * 0.52);
    let leaf = chlorophyll * mix(vec3f(1.0), vec3f(1.13, 0.99, pigment.z), green * min(0.6, pigment.w * 2.5));
    let autumn = leaf * mix(vec3f(1.0), vec3f(1.0, 0.79, 0.92), rust * (1.0 - moss) * 0.84);
    pbr.material.base_color = vec4f(pow(max(autumn, vec3f(0.0)), vec3f(2.2)) * pigment.y, pbr.material.base_color.a);
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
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
    let pigment = vec3f(0.25, 0.47, 0.082) * moss * (0.48 + 1.8 * grain.g);
    let ground = mix(base, pigment, growth * 0.86);
    let display = pow(max(ground, vec3f(0.00001)), vec3f(1.0 / 2.2));
    let peak = max(display.r, max(display.g, display.b));
    let low = min(display.r, min(display.g, display.b));
    let sat = (peak - low) / max(peak, 0.0001);
    let desired_sat = min(0.79, sat * (1.0 + 0.42 * growth));
    let chroma = vec3f(peak) + (display - vec3f(peak)) * desired_sat / max(sat, 0.0001);
    surface.material.base_color = vec4f(pow(max(chroma, vec3f(0.0)), vec3f(2.2)), 1.0);
    surface.material.perceptual_roughness = mix(surface.material.perceptual_roughness, roughness, growth);
    let basis = calculate_tbn_mikktspace(surface.world_normal, in.world_tangent);
    surface.N = normalize(surface.N + basis * vec3f(normal.xy, 0.0) * (growth * 0.65));
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(surface, apply_pbr_lighting(surface));
    return out;
}
";
