use super::*;
use bevy::camera::RenderTarget;
use bevy::render::{
    render_resource::{TextureFormat, TextureUsages},
    renderer::RenderAdapterInfo,
    view::screenshot::{Screenshot, save_to_disk},
};
use std::time::Instant;

pub fn offscreen(
    mut target: Single<&mut RenderTarget, With<Camera3d>>,
    mut images: ResMut<Assets<Image>>,
) {
    let mut image = Image::new_target_texture(1280, 720, TextureFormat::Rgba8UnormSrgb, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    println!("Offscreen 1280x720");
    **target = RenderTarget::Image(images.add(image).into());
}

pub fn capture(
    mut commands: Commands,
    adapter: Res<RenderAdapterInfo>,
    state: (Local<u32>, Local<Option<Instant>>),
    camera: Single<(&mut Transform, &RenderTarget), With<Camera3d>>,
    mut help: Single<&mut Visibility, With<Text>>,
    player: Single<&KinematicCharacterControllerOutput>,
    mut exit: MessageWriter<AppExit>,
) {
    let (mut camera, render_target) = camera.into_inner();
    let (mut frame, mut start) = state;
    if !player.grounded && *frame == 0 {
        return;
    }
    *frame += 1;
    let visual = std::env::var_os("MOSS_VISUAL_ONLY").is_some();
    let warmup = if visual { 8 } else { 90 };
    if *frame == 1 {
        let kind = format!("{:?}", adapter.device_type);
        println!("Adapter {:?} {kind} at 1280x720", adapter.name);
        assert!(
            visual || matches!(kind.as_str(), "IntegratedGpu" | "DiscreteGpu"),
            "Hardware benchmark requires a physical GPU"
        );
    }
    let shots = if std::env::var("MOSS_BACKGROUND").as_deref() == Ok("clouds") {
        &[
            ("island", [0., 12., 40.], [0., 2., 0.]),
            ("mountains", [33., 29., 47.], [0., -12., 0.]),
            ("cloud-bank", [-22., 3., 28.], [-50., -11., -24.]),
            ("rim-cloud", [22., 5., 20.], [5., -3., 15.]),
        ][..]
    } else if std::env::var_os("MOSS_BACKGROUND").is_some() {
        &[("island", [0., 12., 40.], [0., 2., 0.])][..]
    } else {
        &[
            ("bridge", [-4.55, 1.91, 6.44], [-8.5, 0.31, 4.8]),
            ("water", [-5.35, 1.72, 0.85], [-1.95, 3.17, -9.1]),
            ("pool", [-4.76, 1.51, -0.38], [-6.1, 0.16, -1.73]),
            ("rock", [3.6, 1.75, -2.12], [3.64, 0.89, -3.84]),
            ("bark", [1.0, 2.41, -1.65], [4.1, 4.3, -7.9]),
            ("creek", [-7.4, 1.66, 5.19], [-7.84, -0.08, 3.22]),
            ("planks", [-6.8, 1.68, 6.1], [-7.47, 0.53, 6.24]),
        ][..]
    };
    if *frame == warmup {
        commands
            .spawn(Screenshot(render_target.clone()))
            .observe(save_to_disk("entrance.png"));
    }
    if *frame >= warmup + 4 {
        **help = Visibility::Hidden;
        let elapsed = *frame - warmup - 4;
        let index = (elapsed / 8) as usize;
        let &(name, eye, target) = shots.get(index).unwrap_or(&shots[0]);
        *camera =
            Transform::from_translation(Vec3::from(eye)).looking_at(Vec3::from(target), Vec3::Y);
        if index < shots.len() && elapsed % 8 == 4 {
            commands
                .spawn(Screenshot(render_target.clone()))
                .observe(save_to_disk(format!("{name}.png")));
        }
    }
    let benchmark = warmup + 8 * shots.len() as u32 + 8;
    if *frame == benchmark {
        if visual {
            exit.write(AppExit::Success);
            return;
        }
        *start = Some(Instant::now());
    }
    if let Some(t) = *start {
        let n = *frame - benchmark;
        camera.rotate_y(0.002 * n as f32);
        if n == 300 {
            let secs = t.elapsed().as_secs_f64();
            println!(
                "Bridge 300 frames: {:.2} fps, {:.2} ms/frame",
                300. / secs,
                secs * 1000. / 300.
            );
            exit.write(AppExit::Success);
        }
    }
}
