use super::*;
use bevy::{
    animation::AnimationPlugin,
    gltf::GltfPlugin,
    mesh::{MeshPlugin, morph::MorphWeights},
    time::TimeUpdateStrategy,
    world_serialization::WorldSerializationPlugin,
};
use std::time::Duration;

#[test]
fn forest_walk() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        WorldSerializationPlugin,
        ImagePlugin::default(),
        MeshPlugin,
        AnimationPlugin,
        GltfPlugin::default(),
    ))
    .init_asset::<StandardMaterial>()
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1. / 30.,
    )))
    .add_plugins(forest)
    .add_systems(Update, walk);
    app.finish();
    app.cleanup();
    let mut q = app
        .world_mut()
        .query_filtered::<Entity, With<KinematicCharacterController>>();
    let start = std::time::Instant::now();
    let player = loop {
        app.update();
        if let Ok(id) = q.single(app.world())
            && !app.world().resource::<Assets<AnimationClip>>().is_empty()
        {
            break id;
        }
        assert!(start.elapsed().as_secs() < 120, "GLB load timed out");
        std::thread::sleep(Duration::from_millis(10));
    };
    let pos = |a: &App| a.world().get::<Transform>(player).unwrap().translation;
    let grounded = |a: &App| {
        a.world()
            .get::<KinematicCharacterControllerOutput>(player)
            .unwrap()
            .grounded
    };
    let weights = |a: &mut App| {
        let world = a.world_mut();
        let v: Vec<_> = world
            .query::<&MorphWeights>()
            .iter(world)
            .map(|m| m.weights().to_vec())
            .collect();
        assert_eq!(v.len(), 2);
        assert!(v.iter().flatten().all(|x| x.is_finite()));
        v
    };
    for _ in 0..20 {
        app.update();
    }
    println!("spawn {:?} grounded {}", pos(&app), grounded(&app));
    assert!(grounded(&app));
    let particles = |app: &mut App| {
        let world = app.world_mut();
        let mesh = world
            .query_filtered::<&Mesh3d, With<Whitewater>>()
            .single(world)
            .unwrap();
        world
            .resource::<Assets<Mesh>>()
            .get(mesh)
            .unwrap()
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap()
            .chunks_exact(6)
            .filter(|v| v[0][2] < -5.)
            .map(|v| (v[4][1] + v[5][1]) * 0.5)
            .collect::<Vec<_>>()
    };
    let before = particles(&mut app);
    app.update();
    let after = particles(&mut app);
    assert!(
        before
            .iter()
            .zip(&after)
            .filter(|(a, b)| **a - **b > 0.03)
            .count()
            > 100
    );
    assert!(
        before
            .iter()
            .zip(&after)
            .filter(|(a, b)| **b - **a > 0.03)
            .count()
            > 100
    );
    let first = weights(&mut app);
    for _ in 0..15 {
        app.update();
    }
    let second = weights(&mut app);
    println!("water {first:?} -> {second:?}");
    for (a, b) in first.iter().zip(second) {
        assert_ne!(a, &b);
    }
    for _ in 0..45 {
        app.update();
    }
    for (a, b) in first
        .iter()
        .flatten()
        .zip(weights(&mut app).iter().flatten())
    {
        assert!((a - b).abs() < 0.001);
    }
    assert_eq!(q.single(app.world()).unwrap(), player);
    for (z, height) in [(2., 0.), (0., 0.12), (-2., 0.40), (-4., 1.5)] {
        app.world_mut().spawn((
            Transform::from_xyz(0., 29.5 + height, z),
            Collider::cuboid(2., 0.5, 1.),
        ));
    }
    app.world_mut()
        .get_mut::<Transform>(player)
        .unwrap()
        .translation = Vec3::new(0., 31., 2.);
    app.world_mut().resource_mut::<Walk>().velocity = Vec3::ZERO;
    for _ in 0..12 {
        app.update();
    }
    assert!(grounded(&app));
    for _ in 0..90 {
        app.world_mut().resource_mut::<Walk>().velocity.z = -2.4;
        app.update();
    }
    let end = pos(&app);
    assert!(
        (-3.0..-2.5).contains(&end.z) && (end.y - 31.235).abs() < 0.04,
        "ledges and wall {end:?}"
    );
    assert!(grounded(&app));
    for (label, target, start) in [
        (
            "maple",
            Vec3::new(7.15, 0.426, -4.84),
            Vec3::new(7.15, 2.22, -3.54),
        ),
        (
            "rock",
            Vec3::new(3.6, 0.59, -3.85),
            Vec3::new(3.6, 1.36, -2.45),
        ),
    ] {
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation = start;
        app.world_mut().resource_mut::<Walk>().velocity = Vec3::ZERO;
        app.update();
        let mut hit = false;
        for _ in 0..18 {
            app.world_mut().resource_mut::<Walk>().velocity.z = -2.4;
            app.update();
            let world = app.world();
            let output = world
                .get::<KinematicCharacterControllerOutput>(player)
                .unwrap();
            hit |= output.collisions.iter().any(|c| {
                world
                    .get::<Transform>(c.entity)
                    .unwrap()
                    .translation
                    .distance(target)
                    < 0.01
            });
            if hit {
                break;
            }
        }
        let end = pos(&app);
        println!("{label} contact {hit} at {end:?}");
        assert!(hit && end.z < start.z - 0.1 && end.z > target.z);
    }
    let routes: &[&[[f32; 3]]] = &[
        &[
            [4.0, 0.48, 15.7],
            [4.4, 0.42, 13.6],
            [5.9, 0.35, 11.2],
            [5.7, 0.29, 8.9],
        ],
        &[
            [5.7, 0.29, 8.9],
            [8.45, 0.32, 6.55],
            [10.25, 0.39, 4.1],
            [11.6, 0.56, 0.8],
            [11.4, 0.93, -2.5],
            [10.35, 1.53, -5.1],
            [10.65, 1.88, -7.2],
            [12.65, 2.27, -8.45],
            [13.56, 2.01, -6.23],
            [14.04, 1.31, -3.72],
            [13.48, 0.81, -1.36],
            [11.6, 0.56, 0.8],
        ],
        &[
            [5.7, 0.29, 8.9],
            [2.45, 0.27, 7.94],
            [-0.85, 0.26, 7.03],
            [-4.72, 0.31, 6.1],
        ],
        &[
            [-4.72, 0.31, 6.1],
            [-3.52, 0.23, 3.92],
            [-2.72, 0.22, 1.42],
            [-1.03, 0.24, -0.54],
            [1.6, 0.29, -1.44],
            [4.91, 0.33, -1.74],
            [7.55, 0.39, -0.81],
            [9.36, 0.45, 1.47],
            [10.25, 0.39, 4.1],
        ],
        &[
            [-10.03, 0.31, 6.1],
            [-11.93, 0.39, 5.27],
            [-12.29, 0.65, 2.44],
            [-11.14, 0.86, -0.62],
            [-10.61, 1.32, -3.48],
            [-9.02, 1.82, -5.99],
            [-7.63, 2.28, -7.74],
        ],
        &[
            [5.9, 0.35, 11.2],
            [8.25, 0.48, 10.42],
            [11.76, 0.69, 8.15],
            [13.92, 0.78, 5.76],
            [13.12, 0.55, 2.89],
            [11.6, 0.56, 0.8],
        ],
        &[[-4.72, 0.31, 6.1], [-10.03, 0.31, 6.1]],
    ];
    for (i, path) in routes.iter().enumerate() {
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation = Vec3::from(path[0]) + Vec3::Y;
        app.world_mut().resource_mut::<Walk>().velocity = Vec3::ZERO;
        for _ in 0..10 {
            app.update();
        }
        for &p in &path[1..] {
            let target = Vec3::from(p);
            for _ in 0..100 {
                let diff = (target - pos(&app)).with_y(0.);
                if diff.length() < 0.1 {
                    break;
                }
                let mut w = app.world_mut().resource_mut::<Walk>();
                w.velocity = diff.normalize() * 2.4 + Vec3::Y * w.velocity.y;
                app.update();
                assert!(pos(&app).is_finite());
                if i == 6 {
                    assert!(pos(&app).y > 0.98, "bridge {:?}", pos(&app));
                }
            }
            let foot = pos(&app) - 0.835 * Vec3::Y;
            assert!(
                foot.distance(target) < 0.22,
                "route {i} {foot:?} -> {target:?}"
            );
        }
        println!("route {} {:?}", i + 1, pos(&app));
    }
    app.world_mut()
        .get_mut::<Transform>(player)
        .unwrap()
        .translation = Vec3::NEG_Y * 4.;
    app.update();
    assert!(pos(&app).distance(SPAWN) < 0.05);
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<AccumulatedMouseMotion>()
        .init_resource::<AccumulatedMouseScroll>()
        .add_systems(Update, controls.before(walk));
    app.world_mut().resource_mut::<Walk>().active = true;
    let step = |app: &mut App, key: Option<KeyCode>| {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        if let Some(key) = key {
            keys.press(key);
        }
        app.update();
    };
    for _ in 0..20 {
        step(&mut app, None);
    }
    assert!(grounded(&app));
    let base = pos(&app);
    let mut apex = 0.0_f32;
    for frame in 0..36 {
        step(&mut app, matches!(frame, 0 | 12).then_some(KeyCode::Space));
        apex = apex.max(pos(&app).y - base.y);
    }
    assert!((0.92..1.2).contains(&apex), "jump apex {apex}");
    assert!(grounded(&app) && pos(&app).distance(base) < 0.04);
    step(&mut app, Some(KeyCode::F4));
    for _ in 0..28 {
        step(&mut app, Some(KeyCode::ShiftLeft));
    }
    let below = app.world().resource::<Walk>().flight.unwrap();
    assert!(below.y < -3. && pos(&app).distance(base) < 0.04);
    step(&mut app, None);
    assert_eq!(app.world().resource::<Walk>().flight, Some(below));
    app.world_mut()
        .resource_mut::<AccumulatedMouseScroll>()
        .delta
        .y = 1.;
    step(&mut app, Some(KeyCode::Space));
    assert!(app.world().resource::<Walk>().flight.unwrap().y > below.y + 0.21);
    step(&mut app, Some(KeyCode::F4));
    assert!(app.world().resource::<Walk>().flight.is_none());
    for _ in 0..20 {
        step(&mut app, None);
    }
    assert!(grounded(&app) && pos(&app).distance(base) < 0.04);
}

#[test]
fn capture_sprint_pause_and_reset() {
    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<AccumulatedMouseMotion>()
        .init_resource::<AccumulatedMouseScroll>()
        .init_resource::<Walk>()
        .add_systems(Update, (pointer, controls).chain());
    let world = app.world_mut();
    let window = world
        .spawn((
            Window {
                focused: true,
                ..default()
            },
            CursorOptions::default(),
        ))
        .id();
    world.spawn((Text::default(), Visibility::Visible));
    let player = world
        .spawn((
            Transform::default(),
            KinematicCharacterController::default(),
        ))
        .id();
    world
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ShiftLeft);
    app.update();
    let w = app.world().resource::<Walk>();
    assert!((w.velocity.length() - w.sprint).abs() < 0.001);
    assert!(!app.world().get::<CursorOptions>(window).unwrap().visible);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    assert_eq!(app.world().resource::<Walk>().velocity, Vec3::ZERO);
    assert!(app.world().get::<CursorOptions>(window).unwrap().visible);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyR);
    app.update();
    assert_eq!(
        app.world().get::<Transform>(player).unwrap().translation,
        SPAWN
    );
}

#[test]
fn mipmaps_preserve_linear_light_and_repeat() {
    use bevy::image::ImageAddressMode;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let mut image = Image::new(
        Extent3d {
            width: 2,
            height: 2,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        [0, 0, 0, 255, 255, 255, 255, 255].repeat(2),
        TextureFormat::Rgba8UnormSrgb,
        default(),
    );
    image
        .sampler
        .get_or_init_descriptor()
        .set_address_mode(ImageAddressMode::Repeat);
    filter_map(&mut image);
    filter_map(&mut image);
    assert_eq!(image.texture_descriptor.mip_level_count, 2);
    assert_eq!(&image.data.unwrap()[16..], &[188, 188, 188, 255]);
    assert_eq!(
        image.sampler.get_or_init_descriptor().address_mode_u,
        ImageAddressMode::Repeat
    );
}

#[test]
fn forest_view() {
    let mut app = App::new();
    app.add_plugins(TransformPlugin)
        .init_resource::<Assets<Shader>>()
        .init_resource::<Assets<Image>>()
        .add_systems(Startup, view)
        .add_systems(
            PostUpdate,
            (
                bevy::light::cascade::build_directional_light_cascades,
                forest_shadows,
            )
                .chain()
                .after(TransformSystems::Propagate),
        );
    app.update();
    let world = app.world_mut();
    let sky = world.query::<&bevy::light::Skybox>().single(world).unwrap();
    let cube = world
        .resource::<Assets<Image>>()
        .get(sky.image.as_ref().unwrap())
        .unwrap();
    let size = cube.texture_descriptor.size;
    assert_eq!(size.depth_or_array_layers, 6);
    assert_eq!(size.width, size.height);
    assert_eq!(
        cube.data.as_ref().unwrap().len(),
        (24 * size.width * size.height) as usize
    );
    let Projection::Perspective(p) = world
        .query_filtered::<&Projection, With<Camera3d>>()
        .single(world)
        .unwrap()
    else {
        panic!()
    };
    assert!((p.fov.to_degrees() - 68.).abs() < 0.01);
    let far = p.far;
    assert_eq!(world.query::<&SpotLight>().iter(world).count(), 0);
    let (sun, shadows) = world
        .query::<(&DirectionalLight, &bevy::light::CascadeShadowConfig)>()
        .single(world)
        .unwrap();
    assert!(sun.shadow_maps_enabled);
    assert_eq!(shadows.bounds, [far]);
    let camera = world
        .query_filtered::<Entity, With<Camera3d>>()
        .single(world)
        .unwrap();
    let size = world.resource::<DirectionalLightShadowMap>().size as f32;
    let mut first = None;
    for eye in [SPAWN, Vec3::new(-12., 2., 6.), Vec3::new(15., 24., -24.)] {
        *app.world_mut().get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(eye).looking_at(Vec3::ZERO, Vec3::Y);
        app.update();
        let world = app.world_mut();
        let views = world.query::<&Cascades>().single(world).unwrap();
        let [shadow] = views.cascades[&camera].as_slice() else {
            panic!()
        };
        let clip = shadow.clip_from_world;
        assert_eq!(clip, *first.get_or_insert(clip));
        let texel = shadow
            .world_from_cascade
            .transform_vector3(Vec3::X * shadow.texel_size);
        assert!((clip.transform_vector3(texel).x * size * 0.5 - 1.).abs() < 1e-5);
        let near = shadow.world_from_cascade.transform_point3(Vec3::ZERO);
        assert!((clip.transform_point3(near).z - 1.).abs() < 1e-5);
        for radius in [27., 48.] {
            for degree in 0..360 {
                let (x, z) = (degree as f32).to_radians().sin_cos();
                for y in [-4., 35.] {
                    let point = Vec3::new(radius * x, y, radius * z);
                    let ndc = clip.transform_point3(point);
                    assert!(
                        ndc.xy().abs().max_element() < 1. && (0.0..1.0).contains(&ndc.z),
                        "{point:?} -> {ndc:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn background_cycle() {
    let mut app = App::new();
    app.init_resource::<Assets<Shader>>()
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<River>>()
        .init_resource::<Assets<sky::Cloud>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Background>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(Startup, view)
        .add_systems(
            Update,
            (
                sky::cycle,
                sky::apply.run_if(resource_changed::<Background>),
                sky::tag,
                sky::local_clouds.run_if(resource_changed::<Background>),
            )
                .chain(),
        );
    let exterior = app
        .world_mut()
        .spawn((Name::new("Woodland rock"), Visibility::Inherited))
        .id();
    let island = app
        .world_mut()
        .spawn((Name::new("Kokedama Woodland"), Visibility::Inherited))
        .id();
    app.update();
    let mut handles = Vec::new();
    for mode in [
        Background::Forest,
        Background::Space,
        Background::Clouds,
        Background::Forest,
    ] {
        if !handles.is_empty() {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::KeyB);
            app.update();
        }
        let world = app.world_mut();
        assert_eq!(*world.resource::<Background>(), mode);
        assert_eq!(
            world.get::<Visibility>(exterior),
            Some(&if mode == Background::Forest {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            })
        );
        assert!(world.get::<sky::Woodland>(island).is_none());
        let clouds = world
            .query_filtered::<&MeshMaterial3d<sky::Cloud>, With<sky::CloudBank>>()
            .iter(world)
            .count();
        assert_eq!(clouds, if mode == Background::Clouds { 8 } else { 0 });
        let sky = world.query::<&bevy::light::Skybox>().single(world).unwrap();
        let handle = sky.image.clone().unwrap();
        let cube = world.resource::<Assets<Image>>().get(&handle).unwrap();
        let pixels = cube.data.as_ref().unwrap();
        let extent = cube.texture_descriptor.size;
        assert_eq!(extent.depth_or_array_layers, 6);
        assert_eq!(extent.width, extent.height);
        assert_eq!(pixels.len(), (extent.width * extent.height * 24) as usize);
        assert!(pixels.chunks_exact(4).any(|pixel| pixel != &pixels[..4]));
        // The original forest sky intentionally has a uniform downward face.
        if mode != Background::Forest {
            for (index, face) in pixels.chunks_exact(pixels.len() / 6).enumerate() {
                assert!(
                    face.chunks_exact(4).any(|pixel| pixel != &face[..4]),
                    "{mode:?} face {index} is uniform"
                );
            }
        }
        handles.push(handle);
    }
    assert_eq!(handles[0], handles[3]);
    assert_ne!(handles[1], handles[2]);
}
