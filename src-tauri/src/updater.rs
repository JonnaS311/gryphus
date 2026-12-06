//! Actualizaciones automáticas (ver docs/updates.md).
//!
//! Al arrancar se busca una versión nueva en segundo plano y, si la hay, se
//! descarga (sin instalar) y se avisa a todas las ventanas con
//! [`gryphus_ipc::event::UPDATE_READY`]. Se instala cuando el usuario lo pide
//! (`cmd::INSTALL_UPDATE`, que reinicia la app) o, si no, al salir.
//! Nunca se reinicia a la fuerza: hay agentes y terminales vivos.

use std::sync::Mutex;

use gryphus_ipc::UpdateDto;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Actualización descargada y verificada, lista para instalarse.
struct Ready {
    update: Update,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub struct PendingUpdate(Mutex<Option<Ready>>);

impl PendingUpdate {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Ready>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn info(&self) -> Option<UpdateDto> {
        self.lock().as_ref().map(|r| dto(&r.update))
    }

    fn set(&self, update: Update, bytes: Vec<u8>) {
        *self.lock() = Some(Ready { update, bytes });
    }

    fn take(&self) -> Option<Ready> {
        self.lock().take()
    }
}

fn dto(update: &Update) -> UpdateDto {
    UpdateDto {
        version: update.version.clone(),
        notes: update.body.clone().filter(|b| !b.trim().is_empty()),
    }
}

/// ¿Se buscan actualizaciones en este proceso?
pub fn enabled() -> bool {
    should_check(
        cfg!(debug_assertions),
        std::env::var_os("GRYPHUS_NO_UPDATER").is_some(),
        cfg!(target_os = "linux"),
        std::env::var_os("APPIMAGE").is_some(),
    )
}

/// - Nunca en builds de desarrollo ni con `GRYPHUS_NO_UPDATER` (pruebas e2e).
/// - En Linux solo el AppImage se actualiza solo: el `.deb` lo gestiona el
///   gestor de paquetes del sistema.
fn should_check(debug: bool, opted_out: bool, linux: bool, appimage: bool) -> bool {
    !debug && !opted_out && (!linux || appimage)
}

/// Busca y descarga la actualización. Cualquier fallo (sin red, sin release,
/// firma inválida) se ignora: la app sigue normal.
pub async fn check(app: AppHandle) {
    if let Err(e) = try_check(&app).await {
        eprintln!("gryphus: no se pudo comprobar si hay actualizaciones: {e}");
    }
}

async fn try_check(app: &AppHandle) -> tauri_plugin_updater::Result<()> {
    let Some(update) = app.updater()?.check().await? else {
        return Ok(());
    };
    // `download` verifica la firma con la clave pública de tauri.conf.json.
    let bytes = update.download(|_, _| {}, || {}).await?;
    let info = dto(&update);
    app.state::<PendingUpdate>().set(update, bytes);
    let _ = app.emit(gryphus_ipc::event::UPDATE_READY, info);
    Ok(())
}

/// Instala la actualización pendiente (si la hay). En Windows el instalador
/// termina el proceso por su cuenta; en macOS/Linux se reemplaza la app en disco.
/// Devuelve `true` si se instaló algo.
pub fn install_pending(app: &AppHandle) -> tauri_plugin_updater::Result<bool> {
    let Some(ready) = app.state::<PendingUpdate>().take() else {
        return Ok(false);
    };
    ready.update.install(&ready.bytes)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::should_check;

    #[test]
    fn only_checks_in_release_builds_without_opt_out() {
        assert!(should_check(false, false, false, false));
        assert!(!should_check(true, false, false, false));
        assert!(!should_check(false, true, false, false));
    }

    #[test]
    fn on_linux_only_the_appimage_updates_itself() {
        assert!(should_check(false, false, true, true));
        assert!(!should_check(false, false, true, false));
    }
}
