use super::*;
use crate::installer::with_env;
use jni::{
    JNIEnv,
    objects::{JByteArray, JObject, JValue},
};
use std::{io::Write, path::PathBuf};

const ALIAS: &str = "dev.padros.turna.session.v1";
fn path(app: &Platform) -> Result<PathBuf> {
    let dir = app.internal_data_path().ok_or("Özel dizin bulunamadı")?;
    Ok(dir.join("session.v1"))
}
fn keystore<'a>(env: &mut JNIEnv<'a>) -> Result<JObject<'a>> {
    let provider = env.new_string("AndroidKeyStore")?;
    let store = env
        .call_static_method(
            "java/security/KeyStore",
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/KeyStore;",
            &[(&provider).into()],
        )?
        .l()?;
    env.call_method(
        &store,
        "load",
        "(Ljava/security/KeyStore$LoadStoreParameter;)V",
        &[(&JObject::null()).into()],
    )?;
    Ok(store)
}
fn generate<'a>(env: &mut JNIEnv<'a>) -> Result<JObject<'a>> {
    let alias = env.new_string(ALIAS)?;
    let builder = env.new_object(
        "android/security/keystore/KeyGenParameterSpec$Builder",
        "(Ljava/lang/String;I)V",
        &[(&alias).into(), JValue::Int(3)],
    )?;
    for (method, value) in [
        ("setBlockModes", "GCM"),
        ("setEncryptionPaddings", "NoPadding"),
    ] {
        let val = env.new_string(value)?;
        let values = env.new_object_array(1, "java/lang/String", &val)?;
        env.call_method(
            &builder,
            method,
            "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[(&values).into()],
        )?;
    }
    let spec = env
        .call_method(
            &builder,
            "build",
            "()Landroid/security/keystore/KeyGenParameterSpec;",
            &[],
        )?
        .l()?;
    let alg = env.new_string("AES")?;
    let provider = env.new_string("AndroidKeyStore")?;
    let generator = env
        .call_static_method(
            "javax/crypto/KeyGenerator",
            "getInstance",
            "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
            &[(&alg).into(), (&provider).into()],
        )?
        .l()?;
    env.call_method(
        &generator,
        "init",
        "(Ljava/security/spec/AlgorithmParameterSpec;)V",
        &[(&spec).into()],
    )?;
    Ok(env
        .call_method(generator, "generateKey", "()Ljavax/crypto/SecretKey;", &[])?
        .l()?)
}
fn crypt(app: &Platform, data: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    with_env(app, |env, _| {
        let store = keystore(env)?;
        let alias = env.new_string(ALIAS)?;
        let mut key = env
            .call_method(
                &store,
                "getKey",
                "(Ljava/lang/String;[C)Ljava/security/Key;",
                &[(&alias).into(), (&JObject::null()).into()],
            )?
            .l()?;
        if key.is_null() {
            if !encrypt {
                return Err("Anahtar yok".into());
            }
            key = generate(env)?;
        }
        let mode = env.new_string("AES/GCM/NoPadding")?;
        let cipher = env
            .call_static_method(
                "javax/crypto/Cipher",
                "getInstance",
                "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
                &[(&mode).into()],
            )?
            .l()?;
        let mut output = Vec::new();
        let payload = if encrypt {
            env.call_method(
                &cipher,
                "init",
                "(ILjava/security/Key;)V",
                &[JValue::Int(1), (&key).into()],
            )?;
            let iv = JByteArray::from(env.call_method(&cipher, "getIV", "()[B", &[])?.l()?);
            output = env.convert_byte_array(iv)?;
            if output.len() != 12 {
                return Err("Beklenmeyen IV uzunluğu".into());
            }
            data
        } else {
            let (nonce, body) = data.split_at_checked(12).ok_or("Kayıt geçersiz")?;
            let iv = env.byte_array_from_slice(nonce)?;
            let spec = env.new_object(
                "javax/crypto/spec/GCMParameterSpec",
                "(I[B)V",
                &[JValue::Int(128), (&iv).into()],
            )?;
            env.call_method(
                &cipher,
                "init",
                "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
                &[JValue::Int(2), (&key).into(), (&spec).into()],
            )?;
            body
        };
        let bytes = env.byte_array_from_slice(payload)?;
        let result = JByteArray::from(
            env.call_method(&cipher, "doFinal", "([B)[B", &[(&bytes).into()])?
                .l()?,
        );
        output.extend(env.convert_byte_array(result)?);
        Ok(output)
    })
}
pub fn read(app: &Platform) -> Result<Option<Vec<u8>>> {
    let file = path(app)?;
    if !file.try_exists()? {
        return Ok(None);
    }
    Ok(Some(crypt(app, &std::fs::read(file)?, false)?))
}
pub fn write(app: &Platform, data: &[u8]) -> Result<()> {
    let file = path(app)?;
    let bytes = crypt(app, data, true)?;
    let mut tmp = tempfile::NamedTempFile::new_in(file.parent().unwrap())?;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    Ok(())
}
pub fn forget(app: &Platform) -> Result<()> {
    let file = path(app)?;
    if file.try_exists()? {
        std::fs::remove_file(file)?;
    }
    with_env(app, |env, _| {
        let store = keystore(env)?;
        let alias = env.new_string(ALIAS)?;
        env.call_method(
            store,
            "deleteEntry",
            "(Ljava/lang/String;)V",
            &[(&alias).into()],
        )?;
        Ok(())
    })
}
