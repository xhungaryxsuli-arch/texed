use bevy_ecs::prelude::*;
use bevy_input::keyboard::{Key, KeyCode, NativeKey, NativeKeyCode};
use bevy_math::{UVec2, Vec2};
use glfw::Key as K;

/// Az egér aktuális pozíciója az ablakban (ablak-koordináta).
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct Cursor {
    pub position: Vec2,
    /// `true`: az egér az ablakhoz zárva és rejtve, a mozgása végtelen (`MouseMotion`), pl. kamera-forgatáshoz.
    /// A kért állapotot az ablak a következő eseményfeldolgozáskor alkalmazza.
    pub grabbed: bool,
}

/// Szöveges bevitel (a billentyűzetkiosztást és a módosítókat már figyelembe véve).
#[derive(Message, Clone, Copy, Debug)]
pub struct TextInput(pub char);

#[derive(Message, Clone, Copy, Debug)]
pub struct WindowResized {
    pub size: UVec2,
}

#[derive(Message, Clone, Copy, Debug)]
pub struct WindowFocused(pub bool);

/// Fizikai billentyű (`KeyCode`), a GLFW-s kódokból.
pub fn key_code(key: K) -> KeyCode {
    use KeyCode as C;
    match key {
        K::Space => C::Space,
        K::Apostrophe => C::Quote,
        K::Comma => C::Comma,
        K::Minus => C::Minus,
        K::Period => C::Period,
        K::Slash => C::Slash,
        K::Num0 => C::Digit0,
        K::Num1 => C::Digit1,
        K::Num2 => C::Digit2,
        K::Num3 => C::Digit3,
        K::Num4 => C::Digit4,
        K::Num5 => C::Digit5,
        K::Num6 => C::Digit6,
        K::Num7 => C::Digit7,
        K::Num8 => C::Digit8,
        K::Num9 => C::Digit9,
        K::Semicolon => C::Semicolon,
        K::Equal => C::Equal,
        K::A => C::KeyA,
        K::B => C::KeyB,
        K::C => C::KeyC,
        K::D => C::KeyD,
        K::E => C::KeyE,
        K::F => C::KeyF,
        K::G => C::KeyG,
        K::H => C::KeyH,
        K::I => C::KeyI,
        K::J => C::KeyJ,
        K::K => C::KeyK,
        K::L => C::KeyL,
        K::M => C::KeyM,
        K::N => C::KeyN,
        K::O => C::KeyO,
        K::P => C::KeyP,
        K::Q => C::KeyQ,
        K::R => C::KeyR,
        K::S => C::KeyS,
        K::T => C::KeyT,
        K::U => C::KeyU,
        K::V => C::KeyV,
        K::W => C::KeyW,
        K::X => C::KeyX,
        K::Y => C::KeyY,
        K::Z => C::KeyZ,
        K::LeftBracket => C::BracketLeft,
        K::Backslash => C::Backslash,
        K::RightBracket => C::BracketRight,
        K::GraveAccent => C::Backquote,
        K::World1 => C::IntlBackslash,
        K::World2 => C::IntlRo,
        K::Escape => C::Escape,
        K::Enter => C::Enter,
        K::Tab => C::Tab,
        K::Backspace => C::Backspace,
        K::Insert => C::Insert,
        K::Delete => C::Delete,
        K::Right => C::ArrowRight,
        K::Left => C::ArrowLeft,
        K::Down => C::ArrowDown,
        K::Up => C::ArrowUp,
        K::PageUp => C::PageUp,
        K::PageDown => C::PageDown,
        K::Home => C::Home,
        K::End => C::End,
        K::CapsLock => C::CapsLock,
        K::ScrollLock => C::ScrollLock,
        K::NumLock => C::NumLock,
        K::PrintScreen => C::PrintScreen,
        K::Pause => C::Pause,
        K::F1 => C::F1,
        K::F2 => C::F2,
        K::F3 => C::F3,
        K::F4 => C::F4,
        K::F5 => C::F5,
        K::F6 => C::F6,
        K::F7 => C::F7,
        K::F8 => C::F8,
        K::F9 => C::F9,
        K::F10 => C::F10,
        K::F11 => C::F11,
        K::F12 => C::F12,
        K::F13 => C::F13,
        K::F14 => C::F14,
        K::F15 => C::F15,
        K::F16 => C::F16,
        K::F17 => C::F17,
        K::F18 => C::F18,
        K::F19 => C::F19,
        K::F20 => C::F20,
        K::F21 => C::F21,
        K::F22 => C::F22,
        K::F23 => C::F23,
        K::F24 => C::F24,
        K::F25 => C::F25,
        K::Kp0 => C::Numpad0,
        K::Kp1 => C::Numpad1,
        K::Kp2 => C::Numpad2,
        K::Kp3 => C::Numpad3,
        K::Kp4 => C::Numpad4,
        K::Kp5 => C::Numpad5,
        K::Kp6 => C::Numpad6,
        K::Kp7 => C::Numpad7,
        K::Kp8 => C::Numpad8,
        K::Kp9 => C::Numpad9,
        K::KpDecimal => C::NumpadDecimal,
        K::KpDivide => C::NumpadDivide,
        K::KpMultiply => C::NumpadMultiply,
        K::KpSubtract => C::NumpadSubtract,
        K::KpAdd => C::NumpadAdd,
        K::KpEnter => C::NumpadEnter,
        K::KpEqual => C::NumpadEqual,
        K::LeftShift => C::ShiftLeft,
        K::LeftControl => C::ControlLeft,
        K::LeftAlt => C::AltLeft,
        K::LeftSuper => C::SuperLeft,
        K::RightShift => C::ShiftRight,
        K::RightControl => C::ControlRight,
        K::RightAlt => C::AltRight,
        K::RightSuper => C::SuperRight,
        K::Menu => C::ContextMenu,
        K::Unknown => C::Unidentified(NativeKeyCode::Unidentified),
    }
}

/// Logikai billentyű: a nem nyomtatható billentyűk neve, a többié a kiosztás szerinti karakter.
pub fn logical_key(code: KeyCode, text: Option<&str>) -> Key {
    use KeyCode as C;
    let named = match code {
        C::Escape => Key::Escape,
        C::Enter | C::NumpadEnter => Key::Enter,
        C::Tab => Key::Tab,
        C::Space => Key::Space,
        C::Backspace => Key::Backspace,
        C::Delete => Key::Delete,
        C::Insert => Key::Insert,
        C::Home => Key::Home,
        C::End => Key::End,
        C::PageUp => Key::PageUp,
        C::PageDown => Key::PageDown,
        C::ArrowUp => Key::ArrowUp,
        C::ArrowDown => Key::ArrowDown,
        C::ArrowLeft => Key::ArrowLeft,
        C::ArrowRight => Key::ArrowRight,
        C::ShiftLeft | C::ShiftRight => Key::Shift,
        C::ControlLeft | C::ControlRight => Key::Control,
        C::AltLeft => Key::Alt,
        C::AltRight => Key::AltGraph,
        C::SuperLeft | C::SuperRight => Key::Super,
        C::CapsLock => Key::CapsLock,
        C::NumLock => Key::NumLock,
        C::ScrollLock => Key::ScrollLock,
        C::PrintScreen => Key::PrintScreen,
        C::Pause => Key::Pause,
        C::ContextMenu => Key::ContextMenu,
        _ => {
            return match text {
                Some(t) => Key::Character(t.into()),
                None => Key::Unidentified(NativeKey::Unidentified),
            };
        }
    };
    named
}
