mod audio;
mod config;
mod game;
mod look;
mod solid;
mod voxel;

use game::GameApp;
use macroquad::prelude::*;

fn window_conf() -> macroquad::conf::Conf {
    let window = Conf {
        window_title: "Neon Invaders".to_owned(),
        window_width: config::WINDOW_WIDTH as i32,
        window_height: config::WINDOW_HEIGHT as i32,
        high_dpi: true,
        sample_count: 4,
        window_resizable: true,
        ..Default::default()
    };
    // Every draw call into the anti-aliased frame costs a full-screen resolve,
    // so let the 3D models share a few large ones.
    macroquad::conf::Conf {
        miniquad_conf: window,
        draw_call_vertex_capacity: solid::MAX_BATCH_INDICES,
        draw_call_index_capacity: solid::MAX_BATCH_INDICES,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut app = GameApp::new().await;

    let mut fullscreen = false;

    loop {
        if is_key_pressed(KeyCode::F11) {
            fullscreen = !fullscreen;
            set_fullscreen(fullscreen);
            if !fullscreen {
                request_new_screen_size(config::WINDOW_WIDTH, config::WINDOW_HEIGHT);
            }
        }

        let dt = get_frame_time().min(1.0 / 30.0);
        app.update(dt);
        app.draw();
        next_frame().await;
    }
}
