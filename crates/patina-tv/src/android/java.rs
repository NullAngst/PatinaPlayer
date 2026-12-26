//! To and from `dev.patina.tv.Native`: the TV's name, what plays, and the
//! buttons pressed while another app is in front.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};

use android_activity::AndroidAppWaker;
use jni::objects::{GlobalRef, JClass, JString, JValue};
use jni::sys::jint;
use jni::{JNIEnv, JavaVM};
use patina_core::control::play_here::Press;
use patina_core::locks::LockExt;

use crate::screen::Shown;

// Must match Native.java.
const TOGGLE: jint = 1;
const NEXT: jint = 2;
const PREVIOUS: jint = 3;
const PLAY: jint = 4;
const PAUSE: jint = 5;

static VM: OnceLock<JavaVM> = OnceLock::new();
/// The class, kept from when Java called: a thread started in Rust can't
/// look the app's own classes up.
static NATIVE: OnceLock<GlobalRef> = OnceLock::new();
static NAME: Mutex<String> = Mutex::new(String::new());
static PRESSES: Mutex<Option<(Sender<Press>, AndroidAppWaker)>> = Mutex::new(None);

/// What this TV is called in its settings.
pub fn name() -> String {
    let name = patina_core::control::name::tidy(&NAME.locked());
    if name.is_empty() { "TV".into() } else { name }
}

/// The buttons Java hears of. `waker` rouses the main loop for each.
pub fn listen(waker: AndroidAppWaker) -> Receiver<Press> {
    let (tx, rx) = mpsc::channel();
    *PRESSES.locked() = Some((tx, waker));
    rx
}

pub fn show(s: Option<&Shown>) {
    call(|env, class| {
        let Some(s) = s else {
            env.call_static_method(class, "nothing", "()V", &[])?;
            return Ok(());
        };
        let texts = [&s.title, &s.artist, &s.album].map(|t| env.new_string(t));
        let [title, artist, album] = texts;
        let (title, artist, album) = (title?, artist?, album?);
        env.call_static_method(
            class,
            "show",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;ZJ)V",
            &[
                JValue::Object(&title),
                JValue::Object(&artist),
                JValue::Object(&album),
                JValue::Bool(s.playing.into()),
                JValue::Long(s.length_ms as i64),
            ],
        )?;
        for t in [title, artist, album] {
            env.delete_local_ref(t)?;
        }
        Ok(())
    });
}

/// Back was pressed: go, or with something playing, only out of the way.
pub fn leave(playing: bool) {
    call(|env, class| {
        env.call_static_method(class, "leave", "(Z)V", &[JValue::Bool(playing.into())])?;
        Ok(())
    });
}

fn call(f: impl FnOnce(&mut JNIEnv, &JClass) -> jni::errors::Result<()>) {
    let (Some(vm), Some(class)) = (VM.get(), NATIVE.get()) else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread_permanently() else {
        return;
    };
    let class: &JClass = class.as_obj().into();
    if let Err(e) = f(&mut env, class) {
        // One left pending would break the next call.
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        log::warn!("Java said no: {e}");
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_patina_tv_Native_hello<'local>(
    mut env: JNIEnv<'local>,
    class: JClass<'local>,
    name: JString<'local>,
) {
    if let Ok(vm) = env.get_java_vm() {
        let _ = VM.set(vm);
    }
    if let Ok(c) = env.new_global_ref(&class) {
        let _ = NATIVE.set(c);
    }
    if let Ok(n) = env.get_string(&name) {
        *NAME.locked() = n.into();
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_patina_tv_Native_press<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    button: jint,
) {
    let p = match button {
        TOGGLE => Press::Toggle,
        NEXT => Press::Next,
        PREVIOUS => Press::Previous,
        PLAY => Press::Play,
        PAUSE => Press::Pause,
        _ => return,
    };
    if let Some((tx, waker)) = &*PRESSES.locked() {
        let _ = tx.send(p);
        waker.wake();
    }
}
