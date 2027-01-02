//! Java katmanı (MainActivity, LinkService) ile bağlantı.
use crate::{
    call::Mixer,
    net::Sound,
    shared::{Signal, signal},
    voice::Audio,
};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JByteArray, JClass, JObject, JShortArray, JString, JValue},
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
pub fn reset_keyboard(app: &Context) {
    log(call(app, "resetKeyboard", "()V", &[]));
}
pub fn pick_file(app: &Context) {
    log(call(app, "pickFile", "()V", &[]));
}
pub fn browse(app: &Context, url: &str) -> bool {
    crate::installer::open(app, url, "").is_ok()
}
pub fn save(app: &Context, name: &str, data: &[u8]) -> Option<String> {
    let mime = crate::photo::opens(name).unwrap_or("application/octet-stream");
    let saved = crate::installer::save(app, name, mime, data);
    saved.inspect_err(|e| eprintln!("Turna: {e}")).ok()
}
pub fn open_file(app: &Context, place: &str, mime: &str) -> bool {
    crate::installer::open(app, place, mime).is_ok()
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
/// Süren aramanın sesi. Java iş parçacıkları buradan okur.
static LINE: Mutex<Option<Arc<Mixer>>> = Mutex::new(None);
fn serve(name: &str) {
    if let Some(service) = service() {
        log(call(&service, name, "()V", &[]));
    }
}
pub fn ring(chat: &str, title: &str) {
    let Some(service) = service() else { return };
    log(with_env(&service, |env, object| {
        let chat = env.new_string(chat)?;
        let title = env.new_string(title)?;
        let args = [(&chat).into(), (&title).into()];
        let signature = "(Ljava/lang/String;Ljava/lang/String;)V";
        env.call_method(object, "ring", signature, &args)?;
        Ok(())
    }));
}
pub fn ring_off() {
    serve("ringOff");
}
pub fn call_on(mixer: &Arc<Mixer>) {
    *LINE.lock().unwrap() = Some(mixer.clone());
    serve("callOn");
}
pub fn call_mic() {
    serve("callMic");
}
pub fn call_off() {
    // Arama yokken de çağrılır.
    if LINE.lock().unwrap().take().is_some() {
        serve("callOff");
    }
}
pub fn loud(on: bool) {
    if let Some(service) = service() {
        log(call(&service, "loud", "(Z)V", &[JValue::Bool(on as u8)]));
    }
}
pub fn allow_mic(app: &Context) {
    log(call(app, "allowMic", "()V", &[]));
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_LinkService_hang(_: JNIEnv, _: JObject) {
    crate::shared::hang_up();
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_LinkService_speak(
    env: JNIEnv,
    _: JClass,
    pcm: JShortArray,
) -> jboolean {
    let Some(mixer) = LINE.lock().unwrap().clone() else {
        return 0;
    };
    let mut data = [0; 480];
    mixer.speak(&mut data);
    env.set_short_array_region(&pcm, 0, &data).is_ok() as jboolean
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_LinkService_heard(
    env: JNIEnv,
    _: JClass,
    pcm: JShortArray,
) {
    let mixer = LINE.lock().unwrap().clone();
    let mut data = [0; 480];
    if let Some(mixer) = mixer
        && env.get_short_array_region(&pcm, 0, &mut data).is_ok()
    {
        mixer.heard(&data);
    }
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_MainActivity_answer(
    mut env: JNIEnv,
    _: JClass,
    chat: JString,
) {
    if let Ok(chat) = env.get_string(&chat) {
        signal(Signal::PickUp(chat.into()));
    }
}
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_MainActivity_mic(_: JNIEnv, _: JClass, allowed: jboolean) {
    signal(Signal::Mic(allowed != 0));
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
/// Seçilen dosya. Tanıtıcı -1 ise açılamadı.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_MainActivity_file(
    mut env: JNIEnv,
    _: JClass,
    name: JString,
    fd: i32,
) {
    use std::os::fd::FromRawFd;
    let name = env.get_string(&name).map(String::from).unwrap_or_default();
    // detachFd tanıtıcının sahipliğini bize verir.
    let file = (fd >= 0).then(|| unsafe { std::fs::File::from_raw_fd(fd) });
    std::thread::spawn(move || signal(Signal::File(crate::read_file(name, file))));
}
pub fn record(app: &Context) {
    log(call(app, "record", "()V", &[]));
}
pub fn record_stop(app: &Context, keep: bool) {
    log(call(app, "recordStop", "(Z)V", &[JValue::Bool(keep as u8)]));
}
pub fn play(app: &Context, run: u32, data: Sound, from: i64) {
    log(with_env(app, |env, activity| {
        let data = env.byte_array_from_slice(&data)?;
        let args = [
            JValue::Int(run as i32),
            (&data).into(),
            JValue::Int(from as i32),
        ];
        env.call_method(activity, "play", "(I[BI)V", &args)?;
        Ok(())
    }));
}
pub fn play_stop(app: &Context) {
    log(call(app, "playStop", "()V", &[]));
}
/// Türler `MainActivity` içindeki sabitlerle aynıdır.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_padros_turna_MainActivity_audio(
    env: JNIEnv,
    _: JClass,
    kind: i32,
    run: i32,
    length: i32,
    data: JByteArray,
) {
    let run = run as u32;
    signal(Signal::Audio(match kind {
        0 => Audio::Started,
        1 => Audio::Taken(env.convert_byte_array(&data).unwrap_or_default()),
        2 => Audio::Failed("Ses kaydedilemedi. Mikrofonu başka bir uygulama kullanıyor olabilir."),
        3 => Audio::Failed("Sesli mesaj için telefon ayarlarından Turna'ya mikrofon izni ver."),
        4 => Audio::Playing(run, length.max(0) as i64),
        5 => Audio::Ended(run, Ok(())),
        _ => Audio::Ended(run, Err("Ses çalınamadı.")),
    }));
}
