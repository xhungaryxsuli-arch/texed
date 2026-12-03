use super::Result;
use super::input::{Cursor, TextInput, WindowFocused, WindowResized, key_code, logical_key};
use bevy_app::AppExit;
use bevy_ecs::prelude::*;
use bevy_input::{
    ButtonState,
    keyboard::KeyboardInput,
    mouse::{MouseButton, MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel},
};
use bevy_math::{UVec2, Vec2, uvec2};
use glfw::{Action, ClientApiHint, GlfwReceiver, WindowEvent, WindowHint, WindowMode};

/// Az ablak beállításai. Resource: `app.insert_resource(WindowDesc { .. })` a `GraphicsPlugin`
/// hozzáadása előtt, a többi mezőt a `..default()` tölti ki.
#[derive(Resource, Clone, Debug)]
pub struct WindowDesc {
    pub title: String,
    pub size: UVec2,
    pub resizable: bool,
    pub vsync: bool,
    /// MSAA mintaszám a képernyőre (1: kikapcsolva), a GPU által támogatott legnagyobbra szorítva.
    /// A geometria széleit simítja; a textúrák belseje pixeles marad.
    pub msaa: u32,
}

impl Default for WindowDesc {
    fn default() -> Self {
        Self { title: "f".into(), size: uvec2(1280, 720), resizable: true, vsync: true, msaa: 4 }
    }
}

/// A GLFW ablak. Nem `Send`, ezért a runner birtokolja, nem a world.
pub struct Window {
    pub glfw: glfw::Glfw,
    pub window: glfw::PWindow,
    events: GlfwReceiver<(f64, WindowEvent)>,
    last_cursor: Option<Vec2>,
    grabbed: bool,
}

impl Window {
    pub fn new(desc: &WindowDesc) -> Result<Self> {
        let mut glfw = glfw::init(|error, description| {
            eprintln!("[glfw {error:?}] {description}");
        })?;
        glfw.window_hint(WindowHint::ClientApi(ClientApiHint::NoApi));
        glfw.window_hint(WindowHint::Resizable(desc.resizable));

        let (mut window, events) = glfw
            .create_window(desc.size.x, desc.size.y, &desc.title, WindowMode::Windowed)
            .ok_or("Nem sikerült létrehozni az ablakot")?;
        window.set_all_polling(true);
        Ok(Self { glfw, window, events, last_cursor: None, grabbed: false })
    }

    pub fn framebuffer_size(&self) -> (u32, u32) {
        let (w, h) = self.window.get_framebuffer_size();
        (w.max(0) as u32, h.max(0) as u32)
    }

    /// Eseményeket szed a GLFW-ből, és Bevy-üzenetekké/resource-okká alakítja őket.
    pub fn pump(&mut self, world: &mut World) {
        self.glfw.poll_events();
        let window_entity = Entity::PLACEHOLDER;
        // Az egér rögzítése / elengedése a `Cursor::grabbed` szerint (a mozgás-különbség újrakezdődik).
        let grab = world.resource::<Cursor>().grabbed;
        if grab != self.grabbed {
            self.grabbed = grab;
            self.window.set_cursor_mode(if grab { glfw::CursorMode::Disabled } else { glfw::CursorMode::Normal });
            self.last_cursor = None;
        }

        for (_, event) in glfw::flush_messages(&self.events) {
            match event {
                WindowEvent::Close => {
                    world.write_message(AppExit::Success);
                }
                WindowEvent::Key(key, scancode, action, _mods) => {
                    let code = key_code(key);
                    let state = match action {
                        Action::Release => ButtonState::Released,
                        Action::Press | Action::Repeat => ButtonState::Pressed,
                    };
                    let text = (state == ButtonState::Pressed)
                        .then(|| glfw::get_key_name(Some(key), Some(scancode)))
                        .flatten();
                    world.write_message(KeyboardInput {
                        key_code: code,
                        logical_key: logical_key(code, text.as_deref()),
                        state,
                        text: text.as_deref().map(Into::into),
                        repeat: action == Action::Repeat,
                        window: window_entity,
                    });
                }
                WindowEvent::Char(c) => {
                    world.write_message(TextInput(c));
                }
                WindowEvent::MouseButton(button, action, _mods) => {
                    let button = match button {
                        glfw::MouseButton::Button1 => MouseButton::Left,
                        glfw::MouseButton::Button2 => MouseButton::Right,
                        glfw::MouseButton::Button3 => MouseButton::Middle,
                        glfw::MouseButton::Button4 => MouseButton::Back,
                        glfw::MouseButton::Button5 => MouseButton::Forward,
                        other => MouseButton::Other(other as u16),
                    };
                    let state = match action {
                        Action::Release => ButtonState::Released,
                        _ => ButtonState::Pressed,
                    };
                    world.write_message(MouseButtonInput { button, state, window: window_entity });
                }
                WindowEvent::CursorPos(x, y) => {
                    let position = Vec2::new(x as f32, y as f32);
                    let delta = self.last_cursor.map_or(Vec2::ZERO, |last| position - last);
                    self.last_cursor = Some(position);
                    world.resource_mut::<Cursor>().position = position;
                    if delta != Vec2::ZERO {
                        world.write_message(MouseMotion { delta });
                    }
                }
                WindowEvent::Scroll(x, y) => {
                    world.write_message(MouseWheel {
                        unit: MouseScrollUnit::Line,
                        x: x as f32,
                        y: y as f32,
                        window: window_entity,
                        phase: bevy_input::touch::TouchPhase::Moved,
                    });
                }
                WindowEvent::FramebufferSize(w, h) => {
                    world.write_message(WindowResized { size: uvec2(w.max(0) as u32, h.max(0) as u32) });
                }
                WindowEvent::Focus(focused) => {
                    world.write_message(WindowFocused(focused));
                }
                _ => {}
            }
        }
    }
}
