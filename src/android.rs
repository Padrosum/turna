//! Java katmanı (MainActivity, LinkService) ile bağlantı.
use crate::shared::{Signal, signal};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue},
    sys::jboolean,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Etkinlik veya servis. İkisi de Android `Context` nesnesidir.
#[derive(Clone)]
pub struct Context {
    vm: Arc<JavaVM>,
    object: GlobalRef,
}
static SERVICE: Mutex<Option<Context>> = Mutex::new(None);

impl Context {
    pub fn activity(app: &slint::android::AndroidApp) -> Result<Self> {
        // AndroidApp, android_main sürdükçe VM'i ve etkinliği geçerli tutar.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast())? };
        let object = {
            let env = vm.attach_current_thread()?;
            let raw = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
            env.new_global_ref(raw)?
        };
        Ok(Self {
            vm: Arc::new(vm),
            object,
        })
    }
    fn service(env: &JNIEnv, this: &JObject) -> Result<Self> {
        Ok(Self {
            vm: Arc::new(env.get_java_vm()?),
            object: env.new_global_ref(this)?,
        })
    }
}
pub fn with_env<T>(app: &Context, f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<T>) -> Result<T> {
    let mut env = app.vm.attach_current_thread()?;
    let result = env.with_local_frame(48, |env| f(env, app.object.as_obj()));
    if env.exception_check()? {
        env.exception_clear()?;
    }
    result
}
pub fn files_dir(app: &Context) -> Result<PathBuf> {
    with_env(app, |env, context| {
        let dir = env
            .call_method(context, "getFilesDir", "()Ljava/io/File;", &[])?
            .l()?;
        let path = JString::from(
            env.call_method(dir, "getAbsolutePath", "()Ljava/lang/String;", &[])?
                .l()?,
        );
        let path: String = env.get_string(&path)?.into();
        Ok(path.into())
    })
}
fn call(app: &Context, name: &str, signature: &str, args: &[JValue]) -> Result<()> {
    with_env(app, |env, object| {
        env.call_method(object, name, signature, args)?;
        Ok(())
    })
}
fn log(result: Result<()>) {
    if let Err(e) = result {
        eprintln!("Turna: {e}");
    }
}
pub fn link(app: &Context, on: bool) {
    log(call(app, "link", "(Z)V", &[JValue::Bool(on as u8)]));
}
pub fn exempt(app: &Context) {
    log(call(app, "exempt", "()V", &[]));
}
pub fn restricted(app: &Context) -> bool {
    with_env(app, |env, activity| {
        Ok(env.call_method(activity, "restricted", "()Z", &[])?.z()?)
    })
    .unwrap_or(false)
}
pub fn pick(app: &Context) {
    log(call(app, "pick", "()V", &[]));
}
fn service() -> Option<Context> {
    SERVICE.lock().unwrap().clone()
}
pub fn notify(chat: &str, title: &str, body: &str, group: bool) {
    let Some(service) = service() else { return };
    log(with_env(&service, |env, object| {
        let chat = env.new_string(chat)?;
        let title = env.new_string(title)?;
        let body = env.new_string(body)?;
        env.call_method(
            object,
            "message",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V",
            &[
                (&chat).into(),
                (&title).into(),
                (&body).into(),
                JValue::Bool(group as u8),
            ],
        )?;
        Ok(())
    }));
}
pub fn clear(chat: &str) {
    let Some(service) = service() else { return };
    log(with_env(&service, |env, object| {
        let chat = env.new_string(chat)?;
        env.call_method(object, "clear", "(Ljava/lang/String;)V", &[(&chat).into()])?;
        Ok(())
    }));
}
/// Bağlantı kalıcı olarak bitti, servis boşuna çalışmasın.
pub fn closed() {
    if let Some(service) = service() {
        log(call(&service, "finish", "()V", &[]));
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_LinkService_bind(env: JNIEnv, this: JObject) {
    *SERVICE.lock().unwrap() = Context::service(&env, &this).ok();
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_LinkService_unbind(_: JNIEnv, _: JObject) {
    *SERVICE.lock().unwrap() = None;
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_LinkService_resume(
    env: JNIEnv,
    this: JObject,
) -> jboolean {
    match Context::service(&env, &this) {
        Ok(context) => crate::resume(&context) as jboolean,
        Err(_) => 0,
    }
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_MainActivity_open(
    mut env: JNIEnv,
    _: JClass,
    chat: JString,
) {
    if let Ok(chat) = env.get_string(&chat) {
        signal(Signal::Open(chat.into()));
    }
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_MainActivity_photo(
    env: JNIEnv,
    _: JClass,
    data: JByteArray,
) {
    let data = env.convert_byte_array(&data).unwrap_or_default();
    signal(Signal::Photo(if data.is_empty() {
        Err("Fotoğraf okunamadı. Başka bir görsel dene.")
    } else {
        Ok(data)
    }));
}
