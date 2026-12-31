use super::*;

pub(super) fn morning_sky() -> Image {
    let sun = -SUN_DIRECTION.normalize();
    cube::<64>(|ray| {
        let haze = Vec3::new(0.53, 0.62, 0.66);
        let blue = Vec3::new(0.12, 0.31, 0.55);
        let glow = ray.dot(sun).max(0.).powi(14);
        let color = haze.lerp(blue, ray.y.max(0.).sqrt()) + Vec3::new(0.81, 0.62, 0.39) * glow;
        color
    })
}
fn cube<const N: u32>(sample: impl Fn(Vec3) -> Vec3) -> Image {
    use bevy::render::render_resource::{
        Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
    };
    let mut pixels = Vec::with_capacity((6 * N * N * 4) as usize);
    for face in 0..6 {
        for y in 0..N {
            for x in 0..N {
                let u = (2 * x + 1) as f32 / N as f32 - 1.;
                let v = (2 * y + 1) as f32 / N as f32 - 1.;
                let ray = match face {
                    0 => Vec3::new(1., -v, -u),
                    1 => Vec3::new(-1., -v, u),
                    2 => Vec3::new(u, 1., v),
                    3 => Vec3::new(u, -1., -v),
                    4 => Vec3::new(u, -v, 1.),
                    _ => Vec3::new(-u, -v, -1.),
                }
                .normalize();
                let color = sample(ray);
                pixels.extend(color.to_array().map(|v| (255. * v) as u8));
                pixels.push(255);
            }
        }
    }
    let mut sky = Image::new(
        Extent3d {
            width: N,
            height: N,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8Unorm,
        default(),
    );
    sky.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    sky
}

#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Background {
    #[default]
    Forest,
    Space,
    Clouds,
}

pub(super) struct Lighting {
    pub fog: Color,
    pub ambient: Color,
    pub fill: f32,
    pub sun: Color,
    pub lux: f32,
    pub brightness: f32,
}

impl Background {
    pub fn lighting(self) -> Lighting {
        match self {
            Self::Forest => Lighting {
                fog: Color::srgb(0.73, 0.86, 0.94),
                ambient: Color::srgb(0.9, 0.96, 1.),
                fill: 1080.,
                sun: Color::srgb(1., 0.90, 0.71),
                lux: 20900.,
                brightness: 1780.,
            },
            Self::Space => Lighting {
                fog: Color::srgb(0.14, 0.12, 0.32),
                ambient: Color::srgb(0.68, 0.72, 1.),
                fill: 1150.,
                sun: Color::srgb(0.82, 0.87, 1.),
                lux: 13200.,
                brightness: 1140.,
            },
            Self::Clouds => Lighting {
                fog: Color::srgb(0.91, 0.93, 1.),
                ambient: Color::srgb(0.91, 0.95, 1.),
                fill: 1380.,
                sun: Color::srgb(1., 0.93, 0.81),
                lux: 22100.,
                brightness: 1530.,
            },
        }
    }

    pub fn reflection(self) -> Vec4 {
        match self {
            Self::Forest => Vec4::new(0.74, 0.91, 1.08, 1.),
            Self::Space => Vec4::new(0.14, 0.12, 0.47, 0.48),
            Self::Clouds => Vec4::new(0.91, 1.07, 1.24, 1.35),
        }
    }

    fn exterior(self) -> Visibility {
        match self {
            Self::Forest => Visibility::Inherited,
            _ => Visibility::Hidden,
        }
    }
}

#[derive(Component)]
pub(super) struct Woodland;

pub(super) fn tag(
    mut commands: Commands,
    mode: Res<Background>,
    nodes: Query<(Entity, &Name), Added<Name>>,
) {
    for (entity, name) in &nodes {
        if name.as_str().starts_with("Woodland") {
            commands.entity(entity).insert((Woodland, mode.exterior()));
        }
    }
}

pub(super) fn cycle(keys: Res<ButtonInput<KeyCode>>, mut mode: ResMut<Background>) {
    if keys.just_pressed(KeyCode::KeyB) {
        *mode = match *mode {
            Background::Forest => Background::Space,
            Background::Space => Background::Clouds,
            Background::Clouds => Background::Forest,
        };
    }
}

pub(super) fn apply(
    mode: Res<Background>,
    mut cache: Local<HashMap<Background, Handle<Image>>>,
    mut images: ResMut<Assets<Image>>,
    camera: Single<(&mut bevy::light::Skybox, &mut DistanceFog)>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut sun: Single<&mut DirectionalLight>,
    mut clear: ResMut<ClearColor>,
    mut exterior: Query<&mut Visibility, With<Woodland>>,
    mut rivers: ResMut<Assets<River>>,
) {
    let (mut sky, mut fog) = camera.into_inner();
    cache
        .entry(Background::Forest)
        .or_insert_with(|| sky.image.clone().unwrap());
    let image = cache.entry(*mode).or_insert_with(|| {
        images.add(match *mode {
            Background::Forest => morning_sky(),
            Background::Space => cube::<768>(space),
            Background::Clouds => cube::<512>(clouds),
        })
    });
    let light = mode.lighting();
    sky.image = Some(image.clone());
    sky.brightness = light.brightness;
    clear.0 = light.fog;
    fog.color = light.fog;
    ambient.color = light.ambient;
    ambient.brightness = light.fill;
    sun.color = light.sun;
    sun.illuminance = light.lux;
    for mut visibility in &mut exterior {
        *visibility = mode.exterior();
    }
    for (_, river) in rivers.iter_mut() {
        river.extension.reflection = mode.reflection();
    }
}

fn hash(mut n: u32) -> u32 {
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846ca68b);
    n ^ (n >> 16)
}

fn cell(p: Vec3) -> u32 {
    let v = p.floor().as_ivec3().as_uvec3();
    v.x.wrapping_add(v.y.wrapping_mul(577))
        .wrapping_add(v.z.wrapping_mul(132721))
}

fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn noise(p: Vec3) -> f32 {
    let n = cell(p);
    let f = p - p.floor();
    let t = f * f * (3. - 2. * f);
    let row = |i| {
        let a = hash(n.wrapping_add(i)) as f32;
        let b = hash(n.wrapping_add(i + 1)) as f32;
        a + (b - a) * t.x
    };
    let plane = |i| row(i) * (1. - t.y) + row(i + 577) * t.y;
    (plane(0) * (1. - t.z) + plane(132721) * t.z) / u32::MAX as f32
}

fn fractal(mut p: Vec3) -> f32 {
    let mut sum = 0.;
    let mut weight = 0.52;
    for _ in 0..5 {
        sum += weight * noise(p);
        p = p * 2.07 + Vec3::new(17., 31., 7.);
        weight *= 0.5;
    }
    sum
}

fn space(ray: Vec3) -> Vec3 {
    let p = ray * 3.1;
    let warp = fractal(p) - 0.5;
    let dust = fractal(p * 2.3 + Vec3::new(4., 2., -3.) * warp);
    let band = ray.dot(Vec3::new(-0.42, 0.86, -0.25)) + warp * 0.88;
    let veil = 1. / (1. + 24. * band * band);
    let wisps = fractal(p * 5.4 + Vec3::new(0.2, 5.4, 1.6) * warp);
    let gas =
        Vec3::new(0.115, 0.020, 0.18).lerp(Vec3::new(0.014, 0.095, 0.23), smooth(0.5 + 3. * warp));
    let mut color = Vec3::new(0.002, 0.003, 0.010)
        + gas * (0.09 + 1.7 * veil) * dust.powi(2)
        + Vec3::new(0.27, 0.36, 0.52)
            * veil
            * smooth((dust - 0.47) * 4.).powi(2)
            * smooth((wisps - 0.34) * 3.);
    // A faint crescent planet outside the main island silhouette.
    let center = Vec3::new(0.62, 0.12, -1.).normalize();
    let delta = (ray - center) / 0.092;
    let r = delta.length();
    color += Vec3::new(0.014, 0.03, 0.075) * (-15. * (r - 1.).max(0.)).exp();
    if r < 1. {
        let normal = (delta - center * (1. - r * r).sqrt()).normalize();
        let sun = Vec3::new(-0.9, 0.33, -0.22).normalize();
        let phase = normal.dot(sun).max(0.);
        let cloud = fractal(normal * 13.0 + Vec3::new(8., 2., 3.));
        let land = Vec3::new(0.14, 0.23, 0.36)
            .lerp(Vec3::new(0.58, 0.67, 0.74), smooth((cloud - 0.29) * 2.7));
        return color * 0.035
            + land * phase
            + Vec3::new(0.38, 0.59, 0.85) * (phase + 0.07) * r.powi(22);
    }

    // Sparse bright points and much smaller faint stars, instead of a regular
    // spray of large white dots. The 3D grid is continuous over cube edges.
    for scale in [46., 122.] {
        let q = ray * scale;
        let seed = hash(cell(q));
        let offset = Vec3::new(
            (seed & 255) as f32,
            ((seed >> 8) & 255) as f32,
            ((seed >> 16) & 255) as f32,
        );
        let d = (q - q.floor() - (offset * (0.5 / 255.) + 0.25)).length_squared();
        let power = (seed >> 24) as f32 / 255.;
        let intensity = smooth((power - 0.50) * 2.).powi(3);
        let radius = scale * if scale < 60. { 0.0019 } else { 0.00135 };
        let core = (-2.1 * d / (radius * radius)).exp();
        let bright = smooth((power - 0.91) / 0.09);
        let halo = (-7.0 * d / (radius * radius * 14.)).exp() * bright * 0.045;
        let tint = Vec3::new(0.58, 0.8, 1.).lerp(Vec3::new(1., 0.84, 0.67), offset.y / 255.);
        color += tint * (core * intensity * 2.0 + halo);
    }
    color
}

// A distant coast, with deeply cut mountain ridges, shallow turquoise bays and
// aerial perspective. All distances are in the sky's own landscape coordinates.
fn ground_height(p: Vec3) -> f32 {
    let warp = Vec3::new(fractal(p * 0.17), 0., fractal(p * 0.17 + Vec3::splat(62.)));
    let q = p * 0.35 + warp * 1.6;
    let broad = fractal(q * 0.27 + Vec3::new(14., 7., 11.));
    let ridge = 1. - (2. * fractal(q * 1.2 + Vec3::new(11., 3., 52.)) - 1.).abs();
    (broad - 0.475) * 6.5 + ridge.powi(4) * smooth((broad - 0.42) * 8.) * 1.25 - 0.37
}

fn coast(ray: Vec3) -> Vec3 {
    let depth = -ray.y;
    let p = ray * (8. / depth.max(0.045));
    let h = ground_height(p);
    let water = Vec3::new(0.035, 0.17, 0.30);
    if h < 0. {
        let shallows = smooth(1. + h * 2.7).powi(2);
        let swell = fractal(p * 2.4);
        return water.lerp(Vec3::new(0.10, 0.38, 0.42), shallows) + Vec3::splat(0.016 * swell);
    }
    let dx = ground_height(p + Vec3::X * 0.13) - h;
    let dz = ground_height(p + Vec3::Z * 0.13) - h;
    let normal = Vec3::new(-dx, 0.13, -dz).normalize();
    let illumination = 0.40 + 0.60 * normal.dot(-SUN_DIRECTION.normalize()).max(0.);
    let sand = Vec3::new(0.40, 0.40, 0.28);
    let green = Vec3::new(0.065, 0.24, 0.15);
    let rock = Vec3::new(0.17, 0.22, 0.17);
    let mottling = 0.83 + fractal(p * 3.2) * 0.3;
    let land = sand
        .lerp(green, smooth(h * 11.))
        .lerp(rock, smooth((h - 1.02) * 1.25));
    let snow = smooth((h - 2.15) * 1.4) * smooth(normal.y * 2.);
    land.lerp(Vec3::new(0.75, 0.78, 0.80), snow) * illumination * mottling
}

// Local cloud density is broken up into a few discrete banks instead of a flat
// infinite sheet. The distance to the first bank is independent of the coast.
fn clouds(ray: Vec3) -> Vec3 {
    let sun = -SUN_DIRECTION.normalize();
    let glow = ray.dot(sun).max(0.);
    let horizon = Vec3::new(0.50, 0.69, 0.89);
    let pearl = Vec3::new(0.97, 0.95, 0.92);
    let blue = Vec3::new(0.035, 0.18, 0.52);
    let sky = horizon.lerp(blue, (ray.y.max(0.) * 1.5).min(1.).sqrt());
    let cirrus = fractal(ray * Vec3::new(7., 15., 7.) + Vec3::new(5., 3., 1.));
    let upper = sky.lerp(
        pearl,
        0.35 * smooth((cirrus - 0.52) * 6.) * ray.y.max(0.).sqrt(),
    ) + Vec3::new(1., 0.82, 0.59) * (0.18 * glow.powi(10) + glow.powi(180));
    if ray.y >= 0. {
        return upper;
    }
    let depth = -ray.y;
    let haze = smooth(depth * 1.85);
    let land = horizon.lerp(coast(ray), haze * 0.83);
    let mut color = Vec3::ZERO;
    let mut transmission = 1.;
    let shade = Vec3::new(0.21, 0.35, 0.54);
    let light_color = Vec3::new(1.19, 1.14, 1.06);
    for i in 0..12 {
        let h = i as f32 / 11.;
        let p = ray * ((0.67 + h * 0.82) / depth.max(0.024)) + Vec3::new(3.17, 0., 6.8);
        let broad = fractal(p * Vec3::new(0.7, 1.3, 0.7));
        let detail = fractal(p * Vec3::new(2.4, 2.9, 2.4));
        let envelope = (h * std::f32::consts::PI).sin();
        let density = (broad * 0.66 + detail * 0.34 + envelope * 0.10 - 0.525).max(0.);
        if density > 0. {
            let shifted = p + sun * 0.30;
            let shadow = (fractal(shifted * Vec3::new(0.7, 1.3, 0.7)) * 0.66
                + fractal(shifted * Vec3::new(2.4, 2.9, 2.4)) * 0.26
                - 0.50)
                .max(0.);
            let light = (1. - h * 0.31) / (1. + 9.0 * shadow);
            let tint = shade.lerp(light_color, light);
            let opacity = smooth(density * 8.6) * 0.96;
            color += transmission * opacity * tint;
            transmission *= 1. - opacity;
            if transmission < 0.016 {
                break;
            }
        }
    }
    let deck = color + transmission * land;
    upper.lerp(deck, smooth(depth * 7.0))
}

#[derive(Component)]
pub(super) struct CloudBank;

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub(super) struct CloudVolume {
    #[uniform(100)]
    world_to_local: Mat4,
    #[texture(101, dimension = "3d")]
    #[sampler(102)]
    density: Handle<Image>,
}

pub(super) type Cloud = ExtendedMaterial<StandardMaterial, CloudVolume>;
const CLOUD_SHADER: Handle<Shader> =
    bevy::asset::uuid_handle!("5503282f-f6be-4a85-8251-a060873f5529");

impl MaterialExtension for CloudVolume {
    fn fragment_shader() -> ShaderRef {
        CLOUD_SHADER.into()
    }

    fn specialize(
        _: &bevy::pbr::MaterialExtensionPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _: &bevy::mesh::MeshVertexBufferLayoutRef,
        _: bevy::pbr::MaterialExtensionKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        // The proxy's exit may be behind a rock; the fragment shader clips the
        // ray to opaque scene depth instead of losing the visible cloud segment.
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_compare = Some(bevy::render::render_resource::CompareFunction::Always);
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

pub(super) fn register(mut shaders: ResMut<Assets<Shader>>) {
    shaders
        .insert(CLOUD_SHADER.id(), Shader::from_wesl(CLOUD, "cloud.wesl"))
        .unwrap();
}

const CLOUD: &str = r"
import bevy_pbr::{
    prepass::utils::prepass_depth,
    render::{
        forward_io::{VertexOutput, FragmentOutput},
        mesh_view_bindings::view,
        view_transformations::depth_ndc_to_view_z,
    },
};
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> world_to_local: mat4x4f;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var density: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var density_sampler: sampler;

fn sample_cloud(p: vec3f) -> f32 {
    if any(abs(p) >= vec3f(0.5)) { return 0.0; }
    return textureSampleLevel(density, density_sampler, p + 0.5, 0.0).r;
}

@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let start = (world_to_local * vec4f(view.world_position, 1.0)).xyz;
    let end = (world_to_local * in.world_position).xyz;
    let delta = end - start;
    let inv = 1.0 / select(delta, vec3f(0.000001), abs(delta) < vec3f(0.000001));
    let a = (-0.5 - start) * inv;
    let b = (0.5 - start) * inv;
    let lo = min(a, b);
    let enter = clamp(max(lo.x, max(lo.y, lo.z)), 0.0, 1.0);
    let depth = prepass_depth(in.position, 0u);
    var exit = 1.0;
    if depth > 0.0000001 {
        let opaque_z = depth_ndc_to_view_z(depth);
        let proxy_z = (view.view_from_world * in.world_position).z;
        exit = clamp(opaque_z / min(proxy_z, -0.0001), 0.0, 1.0);
    }
    if exit <= enter { discard; }
    let ray = delta * (exit - enter);
    let step_size = length(in.world_position.xyz - view.world_position) * (exit - enter) / 48.0;
    let sun_local = (world_to_local * vec4f(normalize(vec3f(-0.78, 1.33, 1.12)), 0.0)).xyz;
    var transmission = 1.0;
    var light = vec3f(0.0);
    for (var i = 0; i < 48; i++) {
        let p = start + delta * enter + ray * ((f32(i) + 0.5) / 48.0);
        let d = sample_cloud(p);
        if d < 0.002 { continue; }
        var shadow = 0.0;
        for (var j = 1; j <= 6; j++) {
            shadow += sample_cloud(p + sun_local * (f32(j) * 1.6)) * 1.6;
        }
        let direct = exp(-0.53 * shadow);
        let color = vec3f(0.19, 0.30, 0.47) + vec3f(1.02, 0.95, 0.83) * direct;
        let alpha = 1.0 - exp(-0.78 * d * step_size);
        light += transmission * alpha * color;
        transmission *= 1.0 - alpha;
        if transmission < 0.015 { break; }
    }
    let opacity = 1.0 - transmission;
    if opacity < 0.002 { discard; }
    var out: FragmentOutput;
    out.color = vec4f(light / opacity * (1740.0 * view.exposure), opacity);
    return out;
}
";

// Real world-space cloud banks around and slightly below the island. Unlike
// the skybox, these shift with player movement and can be flown through.
pub(super) fn local_clouds(
    mode: Res<Background>,
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut texture: Local<Option<Handle<Image>>>,
    mut mesh: Local<Option<Handle<Mesh>>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Cloud>>,
    banks: Query<Entity, With<CloudBank>>,
) {
    if *mode != Background::Clouds {
        for entity in &banks {
            commands.entity(entity).despawn();
        }
        return;
    }
    if !banks.is_empty() {
        return;
    }
    let density = texture
        .get_or_insert_with(|| images.add(cloud_density()))
        .clone();
    let cube = mesh
        .get_or_insert_with(|| meshes.add(Cuboid::from_size(Vec3::ONE)))
        .clone();
    for (center, size, rotation) in [
        (Vec3::new(-25., -4., -11.), Vec3::new(31., 18., 23.), 0.35),
        (Vec3::new(26., -5., 10.), Vec3::new(32., 18., 23.), -0.5),
        (Vec3::new(-12., -7.8, 21.), Vec3::new(36., 15., 22.), 0.35),
        (Vec3::new(12., -9.5, 20.), Vec3::new(28., 15., 19.), -0.35),
        (Vec3::new(4., -3., -29.), Vec3::new(34., 21., 23.), -0.9),
        (Vec3::new(-7., -14., -9.), Vec3::new(46., 18., 33.), 0.12),
        (Vec3::new(2., -18., -86.), Vec3::new(67., 32., 45.), 0.12),
        (Vec3::new(-68., -13., 13.), Vec3::new(55., 28., 31.), -0.45),
    ] {
        let transform = Transform::from_translation(center)
            .with_scale(size)
            .with_rotation(Quat::from_rotation_y(rotation));
        let material = materials.add(Cloud {
            base: StandardMaterial {
                alpha_mode: AlphaMode::Blend,
                cull_mode: Some(bevy::render::render_resource::Face::Front),
                unlit: true,
                ..default()
            },
            extension: CloudVolume {
                world_to_local: transform.to_matrix().inverse(),
                density: density.clone(),
            },
        });
        commands.spawn((
            CloudBank,
            Mesh3d(cube.clone()),
            MeshMaterial3d(material),
            transform,
            NotShadowCaster,
        ));
    }
}

fn cloud_density() -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const N: u32 = 80;
    let lobes = [
        (Vec3::new(-0.50, -0.03, 0.02), Vec3::new(0.47, 0.57, 0.70)),
        (Vec3::new(-0.16, 0.30, 0.06), Vec3::new(0.41, 0.60, 0.65)),
        (Vec3::new(0.24, 0.13, -0.08), Vec3::new(0.48, 0.72, 0.68)),
        (Vec3::new(0.56, -0.13, 0.08), Vec3::new(0.36, 0.44, 0.51)),
    ];
    let mut voxels = Vec::with_capacity((N * N * N) as usize);
    for z in 0..N {
        for y in 0..N {
            for x in 0..N {
                let p = (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * (2. / N as f32) - 1.;
                let lobes = lobes
                    .iter()
                    .map(|(c, r)| 1. - ((p - *c) / *r).length_squared())
                    .fold(0_f32, f32::max);
                let billow = fractal(p * 5.5 + Vec3::new(34., 9., 16.));
                let erosion = fractal(p * 14. + Vec3::new(2., 9., 1.));
                let value =
                    smooth((lobes + (billow - 0.5) * 0.70 + (erosion - 0.5) * 0.31 - 0.035) * 2.45);
                let edge = smooth((1. - p.abs().max_element()) * 6.);
                voxels.push((value * edge * 255.) as u8);
            }
        }
    }
    Image::new(
        Extent3d {
            width: N,
            height: N,
            depth_or_array_layers: N,
        },
        TextureDimension::D3,
        voxels,
        TextureFormat::R8Unorm,
        default(),
    )
}
