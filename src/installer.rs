// Android 10+ MediaStore handles read grants for the system installer.
use crate::update::Platform;
use jni::{
    JNIEnv, JavaVM,
    objects::{JObject, JString, JValue},
};
use std::io::Write;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MIME: &str = "application/vnd.android.package-archive";

pub(crate) fn with_env<T>(
    app: &Platform,
    f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<T>,
) -> Result<T> {
    // AndroidApp owns the VM and activity for this call. Use a local reference
    // inside a bounded frame, never transfer a JNIEnv between threads.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast())? };
    let mut env = vm.attach_current_thread()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let result = env.with_local_frame(48, |env| f(env, &activity));
    if env.exception_check()? {
        env.exception_clear()?;
    }
    result
}

pub fn stage(
    app: &Platform,
    version: &str,
    download: impl FnOnce() -> Result<Vec<u8>>,
) -> Result<String> {
    let api = with_env(app, |env, _| {
        Ok(env
            .get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
            .i()?)
    })?;
    if api < 29 {
        return Ok(format!(
            "https://github.com/Padrosum/turna/releases/download/v{version}/Turna-arm64.apk"
        ));
    }
    let data = download()?;
    with_env(app, |env, activity| {
        let resolver = env
            .call_method(
                activity,
                "getContentResolver",
                "()Landroid/content/ContentResolver;",
                &[],
            )?
            .l()?;
        let collection = env
            .get_static_field(
                "android/provider/MediaStore$Downloads",
                "EXTERNAL_CONTENT_URI",
                "Landroid/net/Uri;",
            )?
            .l()?;
        let values = env.new_object("android/content/ContentValues", "()V", &[])?;
        for (k, v) in [
            ("_display_name", format!("Turna-{version}.apk")),
            ("mime_type", MIME.into()),
            ("is_pending", "1".into()),
        ] {
            let key = env.new_string(k)?;
            let value = env.new_string(v)?;
            env.call_method(
                &values,
                "put",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[(&key).into(), (&value).into()],
            )?;
        }
        let uri = env
            .call_method(
                &resolver,
                "insert",
                "(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;",
                &[(&collection).into(), (&values).into()],
            )?
            .l()?;
        if uri.is_null() {
            return Err("APK kaydedilemedi".into());
        }
        let mode = env.new_string("w")?;
        let fd = env
            .call_method(
                &resolver,
                "openFileDescriptor",
                "(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;",
                &[(&uri).into(), (&mode).into()],
            )?
            .l()?;
        let raw = env.call_method(&fd, "detachFd", "()I", &[])?.i()?;
        if raw < 0 {
            return Err("APK açılamadı".into());
        }
        use std::os::fd::FromRawFd;
        {
            // detachFd transfers ownership of the descriptor to us.
            let mut file = unsafe { std::fs::File::from_raw_fd(raw) };
            file.write_all(&data)?;
            file.sync_all()?;
        }
        env.call_method(&values, "clear", "()V", &[])?;
        let key = env.new_string("is_pending")?;
        let zero = env.new_string("0")?;
        env.call_method(
            &values,
            "put",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[(&key).into(), (&zero).into()],
        )?;
        let null = JObject::null();
        let n=env.call_method(&resolver,"update","(Landroid/net/Uri;Landroid/content/ContentValues;Ljava/lang/String;[Ljava/lang/String;)I",&[(&uri).into(),(&values).into(),(&null).into(),(&null).into()])?.i()?;
        if n != 1 {
            return Err("APK kaydedilemedi".into());
        }
        let text = JString::from(
            env.call_method(&uri, "toString", "()Ljava/lang/String;", &[])?
                .l()?,
        );
        Ok(env.get_string(&text)?.into())
    })
}
pub fn open(app: &Platform, value: &str) -> Result<()> {
    with_env(app, |env, activity| {
        let action = env.new_string("android.intent.action.VIEW")?;
        let raw = env.new_string(value)?;
        let uri = env
            .call_static_method(
                "android/net/Uri",
                "parse",
                "(Ljava/lang/String;)Landroid/net/Uri;",
                &[(&raw).into()],
            )?
            .l()?;
        let intent = env.new_object(
            "android/content/Intent",
            "(Ljava/lang/String;Landroid/net/Uri;)V",
            &[(&action).into(), (&uri).into()],
        )?;
        if value.starts_with("content:") {
            let mime = env.new_string(MIME)?;
            env.call_method(
                &intent,
                "setDataAndType",
                "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
                &[(&uri).into(), (&mime).into()],
            )?;
            env.call_method(
                &intent,
                "addFlags",
                "(I)Landroid/content/Intent;",
                &[JValue::Int(1)],
            )?;
        }
        env.call_method(
            activity,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[(&intent).into()],
        )?;
        Ok(())
    })
}
