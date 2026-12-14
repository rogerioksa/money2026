//! Money 2026 — casca Tauri 2 (desktop + mobile) sobre `money-core`/`money-db`.
//!
//! O mesmo binário/lib atende Windows/macOS/Linux e Android/iOS: apenas os
//! comandos Tauri abaixo expõem o núcleo. O banco SQLite vive no diretório
//! de dados do app (`money2026.sqlite`), com o mesmo schema do app Python.

use chrono::Datelike;
use money_core::{
    Account as CoreAccount, Category as CoreCategory, IsoDate, Title as CoreTitle,
    Transaction as CoreTransaction,
};
use money_db::{
    AccountRow, BackupInfo, Balances, CategoryRow, Db, ImportCommitItem, ImportCommitResult,
    NfeImportResult, ProfileRow, ReconciliationSummary, SessionSummary, TitleRow, TransactionRow,
    SCHEMA_VERSION,
};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

pub struct DbState {
    pub db: Mutex<Db>,
    /// Usuário da sessão desbloqueada (None = tela de login/bloqueado).
    pub session: Mutex<Option<String>>,
}

/// Atualização conferida no GitHub aguardando instalação (se houver).
pub struct UpdateState(pub Mutex<Option<tauri_plugin_updater::Update>>);

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub available: bool,
    pub current_version: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub date: Option<String>,
    pub error: Option<String>,
}

fn update_info_none(current: String, error: Option<String>) -> UpdateInfo {
    UpdateInfo {
        available: false,
        current_version: current,
        version: None,
        notes: None,
        date: None,
        error,
    }
}

/// Verifica no GitHub (endpoint `latest.json` configurado no tauri.conf)
/// se há uma versão mais nova. Erros sao devolvidos em `error` (a UI decide
/// mostrar ou ignorar na checagem automatica de abertura).
#[tauri::command]
async fn check_for_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, UpdateState>,
) -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let updater = match app.updater() {
        Ok(updater) => updater,
        Err(e) => return Ok(update_info_none(current, Some(e.to_string()))),
    };
    match updater.check().await {
        Ok(Some(update)) => {
            let info = UpdateInfo {
                available: true,
                current_version: update.current_version.clone(),
                version: Some(update.version.clone()),
                notes: update.body.clone(),
                date: update.date.map(|d| d.to_string()),
                error: None,
            };
            *state.0.lock().unwrap() = Some(update);
            Ok(info)
        }
        Ok(None) => Ok(update_info_none(current, None)),
        Err(e) => Ok(update_info_none(current, Some(e.to_string()))),
    }
}

/// Baixa a atualização conferida, verifica a assinatura e instala.
/// Progresso e emitido como evento `update-progress` {chunk,total}.
/// No Windows o instalador encerra o aplicativo ao concluir.
#[tauri::command]
async fn install_pending_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, UpdateState>,
) -> Result<(), String> {
    let update = state.0.lock().unwrap().take().ok_or_else(|| {
        "nenhuma atualização pendente — verifique atualizações primeiro".to_string()
    })?;
    let app_progress = app.clone();
    update
        .download_and_install(
            move |chunk_length, content_length| {
                let _ = app_progress.emit(
                    "update-progress",
                    serde_json::json!({ "chunk": chunk_length, "total": content_length }),
                );
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    // No Windows o instalador ja encerra o app; nas demais plataformas
    // reiniciamos para a nova versao assumir.
    app.restart()
}

#[derive(Debug, Clone, Serialize)]
pub struct AppStatus {
    pub app_version: &'static str,
    pub core_version: &'static str,
    pub schema_version: i64,
    pub database: String,
}

fn lock_db<'a>(
    state: &'a tauri::State<'a, DbState>,
) -> Result<std::sync::MutexGuard<'a, Db>, String> {
    // Ponto único de bloqueio: nenhum comando de dados roda sem sessão.
    {
        let session = state
            .session
            .lock()
            .map_err(|_| "sessão temporariamente indisponível".to_string())?;
        if session.is_none() {
            return Err("sessão bloqueada — faça login para continuar".to_string());
        }
    }
    state
        .db
        .lock()
        .map_err(|_| "banco temporariamente indisponível".to_string())
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthStatusInfo {
    pub registered: bool,
    pub unlocked: bool,
    pub username: Option<String>,
}

/// Estado da autenticação local (sem dados sensíveis): usado pela tela de
/// login para decidir entre "criar acesso inicial" e "entrar".
#[tauri::command]
fn auth_status(state: tauri::State<'_, DbState>) -> Result<AuthStatusInfo, String> {
    let first = {
        let db = state
            .db
            .lock()
            .map_err(|_| "banco temporariamente indisponível".to_string())?;
        db.first_user().map_err(|e| e.to_string())?
    };
    let session = state
        .session
        .lock()
        .map_err(|_| "sessão temporariamente indisponível".to_string())?
        .clone();
    Ok(AuthStatusInfo {
        registered: first.is_some(),
        unlocked: session.is_some(),
        username: session.or_else(|| first.map(|u| u.username)),
    })
}

/// Primeiro acesso: cria o único usuário local e já desbloqueia a sessão.
#[tauri::command]
fn register_user(
    state: tauri::State<'_, DbState>,
    username: String,
    password: String,
) -> Result<String, String> {
    let user = {
        let db = state
            .db
            .lock()
            .map_err(|_| "banco temporariamente indisponível".to_string())?;
        db.create_user(&username, &password)
            .map_err(|e| e.to_string())?
    };
    *state
        .session
        .lock()
        .map_err(|_| "sessão temporariamente indisponível".to_string())? =
        Some(user.username.clone());
    Ok(user.username)
}

#[tauri::command]
fn login_user(
    state: tauri::State<'_, DbState>,
    username: String,
    password: String,
) -> Result<String, String> {
    let user = {
        let db = state
            .db
            .lock()
            .map_err(|_| "banco temporariamente indisponível".to_string())?;
        db.authenticate(&username, &password)
            .map_err(|e| e.to_string())?
    };
    let Some(user) = user else {
        return Err("Usuário ou senha inválidos".to_string());
    };
    *state
        .session
        .lock()
        .map_err(|_| "sessão temporariamente indisponível".to_string())? =
        Some(user.username.clone());
    Ok(user.username)
}

/// Redefinicao local de senha na tela de login (acesso fisico ao app):
/// substitui a senha do usuario unico e ja desbloqueia a sessao.
#[tauri::command]
fn reset_password(state: tauri::State<'_, DbState>, password: String) -> Result<String, String> {
    let user = {
        let db = state
            .db
            .lock()
            .map_err(|_| "banco temporariamente indisponível".to_string())?;
        db.reset_user_password(&password)
            .map_err(|e| e.to_string())?
    };
    *state
        .session
        .lock()
        .map_err(|_| "sessão temporariamente indisponível".to_string())? =
        Some(user.username.clone());
    Ok(user.username)
}

/// Troca de senha autenticada em Configurações: exige sessão ativa e a
/// senha atual correta; a sessão permanece desbloqueada.
#[tauri::command]
fn change_password(
    state: tauri::State<'_, DbState>,
    current_password: String,
    new_password: String,
) -> Result<(), String> {
    // lock_db exige sessão desbloqueada (mesma trava dos comandos de dados).
    let db = lock_db(&state)?;
    db.change_user_password(&current_password, &new_password)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn lock_session(state: tauri::State<'_, DbState>) -> Result<(), String> {
    *state
        .session
        .lock()
        .map_err(|_| "sessão temporariamente indisponível".to_string())? = None;
    Ok(())
}

/// Status da aplicação e das camadas (diagnóstico rápido na UI).
#[tauri::command]
fn app_status(
    state: tauri::State<'_, DbState>,
    app: tauri::AppHandle,
) -> Result<AppStatus, String> {
    let _db = lock_db(&state)?;
    let database = app
        .path()
        .app_data_dir()
        .map(|dir| dir.join("money2026.sqlite").display().to_string())
        .unwrap_or_else(|_| "money2026.sqlite".to_string());
    Ok(AppStatus {
        app_version: env!("CARGO_PKG_VERSION"),
        core_version: money_core::CORE_VERSION,
        schema_version: SCHEMA_VERSION,
        database,
    })
}

#[tauri::command]
fn create_profile(
    state: tauri::State<'_, DbState>,
    profile: money_db::ProfileInput,
) -> Result<ProfileRow, String> {
    lock_db(&state)?
        .create_profile_full(&profile)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_profile(
    state: tauri::State<'_, DbState>,
    profile_id: i64,
    profile: money_db::ProfileInput,
) -> Result<ProfileRow, String> {
    lock_db(&state)?
        .update_profile(profile_id, &profile)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn mei_report(
    state: tauri::State<'_, DbState>,
    profile_id: i64,
    year: i32,
) -> Result<money_db::MeiReport, String> {
    lock_db(&state)?
        .mei_monthly_report(profile_id, year)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn mei_caderno(
    state: tauri::State<'_, DbState>,
    profile_id: i64,
    year: i32,
    month: u32,
) -> Result<money_db::MeiCaderno, String> {
    lock_db(&state)?
        .mei_monthly_caderno(profile_id, year, month)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn mei_das(
    state: tauri::State<'_, DbState>,
    profile_id: i64,
    year: i32,
) -> Result<money_core::DasMei, String> {
    let db = lock_db(&state)?;
    let profile = db.get_profile(profile_id).map_err(|e| e.to_string())?;
    let activities: Vec<String> = profile
        .activity
        .split(',')
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect();
    let refs: Vec<&str> = activities.iter().map(|s| s.as_str()).collect();
    Ok(money_core::das_mei(year, &refs))
}

#[tauri::command]
fn mei_export_csv(
    state: tauri::State<'_, DbState>,
    profile_id: i64,
    year: i32,
) -> Result<String, String> {
    lock_db(&state)?
        .mei_export_csv(profile_id, year)
        .map_err(|e| e.to_string())
}

/// Gera o CSV do MEI e grava em `<pasta do banco>/exports/mei-<ano>.csv`
/// (sem download via blob, que o WebView pode ignorar). Retorna o caminho.
#[tauri::command]
fn save_mei_csv(
    state: tauri::State<'_, DbState>,
    profile_id: i64,
    year: i32,
) -> Result<String, String> {
    let (csv, db_path) = {
        let db = lock_db(&state)?;
        let csv = db
            .mei_export_csv(profile_id, year)
            .map_err(|e| e.to_string())?;
        let path = db
            .database_path()
            .map(|p| p.to_path_buf())
            .ok_or_else(|| "banco em memória não tem pasta de exports".to_string())?;
        (csv, path)
    };
    let dir = db_path
        .parent()
        .map(|p| p.join("exports"))
        .ok_or_else(|| "pasta do banco inválida".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("mei-{year}.csv"));
    std::fs::write(&file, csv).map_err(|e| e.to_string())?;
    Ok(file.display().to_string())
}

/// Gera o PDF dos relatórios em `exports/relatorio-<data>.pdf` ao lado do
/// banco e devolve o caminho completo.
#[tauri::command]
fn export_reports_pdf(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
) -> Result<String, String> {
    let db = lock_db(&state)?;
    let base = db
        .database_path()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| "banco em memória não tem pasta de exports".to_string())?;
    let dir = base
        .parent()
        .map(|p| p.join("exports"))
        .ok_or_else(|| "pasta do banco inválida".to_string())?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let file = dir.join(format!("relatorio-{stamp}.pdf"));
    db.export_reports_pdf(profile_id, &file)
        .map_err(|e| e.to_string())?;
    Ok(file.display().to_string())
}

#[tauri::command]
fn delete_profile(state: tauri::State<'_, DbState>, profile_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_profile(profile_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_profiles(state: tauri::State<'_, DbState>) -> Result<Vec<ProfileRow>, String> {
    lock_db(&state)?.list_profiles().map_err(|e| e.to_string())
}

#[tauri::command]
fn create_account(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    account: CoreAccount,
) -> Result<AccountRow, String> {
    lock_db(&state)?
        .create_account(profile_id, &account)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_accounts(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
) -> Result<Vec<AccountRow>, String> {
    lock_db(&state)?
        .list_accounts(profile_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_account(
    state: tauri::State<'_, DbState>,
    account_id: i64,
    account: CoreAccount,
) -> Result<AccountRow, String> {
    lock_db(&state)?
        .update_account(account_id, &account)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_account(state: tauri::State<'_, DbState>, account_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_account(account_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_categories(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    kind: Option<String>,
) -> Result<Vec<CategoryRow>, String> {
    let kind = match &kind {
        Some(text) if !text.trim().is_empty() => {
            Some(money_core::CategoryKind::parse(text).map_err(|e| e.to_string())?)
        }
        _ => None,
    };
    lock_db(&state)?
        .list_categories(profile_id, kind)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_category(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    category: CoreCategory,
) -> Result<CategoryRow, String> {
    lock_db(&state)?
        .create_category(profile_id, &category)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_category(
    state: tauri::State<'_, DbState>,
    category_id: i64,
    category: CoreCategory,
) -> Result<CategoryRow, String> {
    lock_db(&state)?
        .update_category(category_id, &category)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_category(state: tauri::State<'_, DbState>, category_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_category(category_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn account_balances(
    state: tauri::State<'_, DbState>,
    account_id: i64,
    as_of: Option<String>,
) -> Result<Balances, String> {
    let as_of_date = match &as_of {
        Some(text) if !text.trim().is_empty() => {
            Some(IsoDate::parse(text).map_err(|e| e.to_string())?)
        }
        _ => None,
    };
    lock_db(&state)?
        .account_balances(account_id, as_of_date)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_transaction(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    transaction: CoreTransaction,
) -> Result<TransactionRow, String> {
    lock_db(&state)?
        .create_transaction(profile_id, &transaction)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_transactions(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    account_id: Option<i64>,
    start: Option<String>,
    end: Option<String>,
) -> Result<Vec<TransactionRow>, String> {
    lock_db(&state)?
        .list_transactions(profile_id, account_id, start.as_deref(), end.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_transaction(
    state: tauri::State<'_, DbState>,
    transaction_id: i64,
    transaction: CoreTransaction,
) -> Result<TransactionRow, String> {
    lock_db(&state)?
        .update_transaction(transaction_id, &transaction)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_transaction(state: tauri::State<'_, DbState>, transaction_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_transaction(transaction_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_title(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    title: CoreTitle,
) -> Result<TitleRow, String> {
    lock_db(&state)?
        .create_title(profile_id, &title)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_titles(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    status: Option<String>,
) -> Result<Vec<TitleRow>, String> {
    let status = match &status {
        Some(text) if !text.trim().is_empty() => {
            Some(money_core::TitleStatus::parse(text).map_err(|e| e.to_string())?)
        }
        _ => None,
    };
    lock_db(&state)?
        .list_titles(profile_id, status)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_title(
    state: tauri::State<'_, DbState>,
    title_id: i64,
    title: CoreTitle,
) -> Result<TitleRow, String> {
    lock_db(&state)?
        .update_title(title_id, &title)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_title(state: tauri::State<'_, DbState>, title_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_title(title_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn settle_title(
    state: tauri::State<'_, DbState>,
    title_id: i64,
    transaction_id: i64,
) -> Result<(TitleRow, TransactionRow), String> {
    lock_db(&state)?
        .settle_title(title_id, transaction_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn unsettle_transaction(
    state: tauri::State<'_, DbState>,
    transaction_id: i64,
) -> Result<Option<TitleRow>, String> {
    lock_db(&state)?
        .unsettle_transaction(transaction_id)
        .map_err(|e| e.to_string())
}

fn database_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("diretório de dados indisponível: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("não foi possível criar {dir:?}: {e}"))?;
    let dest = dir.join("money2026.sqlite");
    // Migração automática de primeiro uso a partir do banco do app legado
    // em Python (money99.sqlite): copia uma única vez, sem tocar no original.
    let cwd = std::env::current_dir().unwrap_or_default();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|dir| dir.to_path_buf()));
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let candidates =
        money_db::legacy_database_candidates(&cwd, exe_dir.as_deref(), appdata.as_deref());
    match money_db::migrate_legacy_database(&dest, &candidates) {
        Ok(true) => eprintln!("[money2026] banco legado migrado para {dest:?}"),
        Ok(false) => {}
        Err(e) => return Err(format!("falha ao migrar o banco de dados legado: {e}")),
    }
    Ok(dest)
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewItem {
    pub date: String,
    pub amount: i64,
    pub description: String,
    pub external_id: String,
    pub raw_category: String,
    pub suggested_category_id: Option<i64>,
    pub duplicate: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewImport {
    pub count: usize,
    pub skipped_duplicates: usize,
    pub transactions: Vec<PreviewItem>,
}

/// Pré-visualiza um extrato (OFX/QIF/CSV/texto): classifica duplicados e
/// sugere a categoria pelo histórico da descrição.
#[tauri::command]
fn preview_import(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    account_id: Option<i64>,
    content: String,
    filename: String,
) -> Result<PreviewImport, String> {
    let current_year = chrono::Local::now().year();
    let parsed = money_core::parse_statement_with_year(&content, &filename, current_year)
        .map_err(|e| e.to_string())?;
    let db = lock_db(&state)?;
    let mut items = Vec::with_capacity(parsed.len());
    let mut skipped = 0usize;
    for txn in &parsed {
        let duplicate = match account_id {
            Some(acc) => {
                (!txn.external_id.is_empty()
                    && db
                        .get_transaction_by_external_id(acc, &txn.external_id)
                        .map_err(|e| e.to_string())?
                        .is_some())
                    || db
                        .transaction_exists(
                            acc,
                            &txn.date.to_string(),
                            txn.amount,
                            &txn.description,
                        )
                        .map_err(|e| e.to_string())?
            }
            None => false,
        };
        if duplicate {
            skipped += 1;
        }
        let suggested_category_id = db
            .suggest_category_id(profile_id, &txn.description)
            .map_err(|e| e.to_string())?;
        items.push(PreviewItem {
            date: txn.date.to_string(),
            amount: txn.amount,
            description: txn.description.clone(),
            external_id: txn.external_id.clone(),
            raw_category: txn.raw_category.clone(),
            suggested_category_id,
            duplicate,
        });
    }
    Ok(PreviewImport {
        count: items.len(),
        skipped_duplicates: skipped,
        transactions: items,
    })
}

/// Importa os itens confirmados do preview (deduplicado no banco).
#[tauri::command]
fn commit_import(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    account_id: i64,
    items: Vec<ImportCommitItem>,
) -> Result<ImportCommitResult, String> {
    lock_db(&state)?
        .import_transactions(profile_id, account_id, &items)
        .map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewNfe {
    pub nfe: money_core::NfeData,
    pub duplicate: bool,
    pub dest_matches_profile: bool,
    pub warnings: Vec<String>,
}

/// Pré-visualiza a NF-e do fornecedor (XML): conferências de chave/totais,
/// duplicidade pela chave de acesso e destinatário x perfil ativo.
#[tauri::command]
fn preview_nfe_import(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    content: String,
) -> Result<PreviewNfe, String> {
    let nfe = money_core::parse_nfe_xml(&content).map_err(|e| e.to_string())?;
    let db = lock_db(&state)?;
    let duplicate = db
        .title_by_nfe_key(profile_id, &nfe.access_key)
        .map_err(|e| e.to_string())?
        .is_some();
    let mut warnings = money_core::nfe_warnings(&nfe);
    let digits = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>();
    let dest_matches_profile = match profile_id {
        Some(pid) => {
            let profile = db.get_profile(pid).map_err(|e| e.to_string())?;
            let profile_doc = digits(&profile.cnpj);
            if profile_doc.is_empty() {
                warnings.push(
                    "Perfil sem CNPJ/CPF cadastrado: destinatário da NF-e não conferido."
                        .to_string(),
                );
                true
            } else {
                let ok = profile_doc == digits(&nfe.recipient_document);
                if !ok {
                    warnings.push(
                        "Destinatário da NF-e difere do CNPJ/CPF do perfil ativo — a importação será recusada."
                            .to_string(),
                    );
                }
                ok
            }
        }
        None => true,
    };
    Ok(PreviewNfe {
        nfe,
        duplicate,
        dest_matches_profile,
        warnings,
    })
}

/// Importa a NF-e do fornecedor: favorecido, itens/estoque (opcional) e
/// títulos a pagar pelas duplicatas, deduplicado pela chave de acesso.
#[tauri::command]
fn commit_nfe_import(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    content: String,
    account_id: Option<i64>,
    category_id: Option<i64>,
    import_items: Option<bool>,
) -> Result<NfeImportResult, String> {
    let nfe = money_core::parse_nfe_xml(&content).map_err(|e| e.to_string())?;
    lock_db(&state)?
        .import_nfe(
            profile_id,
            &nfe,
            account_id,
            category_id,
            import_items.unwrap_or(false),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_backup(state: tauri::State<'_, DbState>) -> Result<BackupInfo, String> {
    lock_db(&state)?.create_backup().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_backups(state: tauri::State<'_, DbState>) -> Result<Vec<BackupInfo>, String> {
    lock_db(&state)?.list_backups().map_err(|e| e.to_string())
}

#[tauri::command]
fn restore_backup(state: tauri::State<'_, DbState>, name: String) -> Result<BackupInfo, String> {
    lock_db(&state)?
        .restore_backup(&name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn reconciliation_summary(
    state: tauri::State<'_, DbState>,
    account_id: i64,
) -> Result<ReconciliationSummary, String> {
    lock_db(&state)?
        .reconciliation_summary(account_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn start_reconcile_session(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    account_id: i64,
    statement_date: String,
    statement_balance: i64,
) -> Result<SessionSummary, String> {
    let date = IsoDate::parse(&statement_date).map_err(|e| e.to_string())?;
    lock_db(&state)?
        .create_reconcile_session(profile_id, account_id, date, statement_balance)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn reconcile_up_to(
    state: tauri::State<'_, DbState>,
    session_id: i64,
    transaction_ids: Option<Vec<i64>>,
) -> Result<SessionSummary, String> {
    lock_db(&state)?
        .reconcile_up_to(session_id, transaction_ids.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn close_reconcile_session(
    state: tauri::State<'_, DbState>,
    session_id: i64,
) -> Result<SessionSummary, String> {
    lock_db(&state)?
        .close_reconcile_session(session_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn reopen_reconcile_session(
    state: tauri::State<'_, DbState>,
    session_id: i64,
) -> Result<SessionSummary, String> {
    lock_db(&state)?
        .reopen_reconcile_session(session_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_reconciled(
    state: tauri::State<'_, DbState>,
    transaction_id: i64,
    reconciled: bool,
) -> Result<(), String> {
    lock_db(&state)?
        .set_reconciled(transaction_id, reconciled, None)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_reconcile_sessions(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    account_id: Option<i64>,
) -> Result<Vec<SessionSummary>, String> {
    lock_db(&state)?
        .list_reconcile_sessions(profile_id, account_id)
        .map_err(|e| e.to_string())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CnpjLookupResult {
    pub data: money_core::CnpjData,
    pub activity_check: money_core::ActivityCheck,
}

const ANEXO_XI_URL: &str =
    "https://www8.receita.fazenda.gov.br/SimplesNacional/Arquivos/manual/Anexo_XI.pdf";

fn current_month() -> String {
    chrono::Local::now().format("%Y-%m").to_string()
}

fn read_anexo_cache(
    path: &std::path::Path,
    month_key: &str,
) -> Option<std::collections::HashSet<String>> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    if value.get("month")?.as_str()? != month_key {
        return None;
    }
    let items = value.get("cnaes")?.as_array()?;
    if items.is_empty() {
        return None;
    }
    Some(
        items
            .iter()
            .filter_map(|item| item.as_str().map(|s| s.to_string()))
            .collect(),
    )
}

fn allowed_mei_cnaes(app: &tauri::AppHandle) -> Result<std::collections::HashSet<String>, String> {
    let month_key = current_month();
    let app_dir = app.path().app_data_dir().unwrap_or_default();
    let cache_path = app_dir.join("anexo_xi_cnaes.json");
    if let Some(codes) = read_anexo_cache(&cache_path, &month_key) {
        return Ok(codes);
    }
    // Reaproveita o cache do app legado Python quando presente (data/anexo_xi_cnaes.json).
    if let Ok(cwd) = std::env::current_dir() {
        if let Some(codes) =
            read_anexo_cache(&cwd.join("data").join("anexo_xi_cnaes.json"), &month_key)
        {
            return Ok(codes);
        }
    }

    let mut bytes = Vec::new();
    {
        use std::io::Read;
        let response = ureq::get(ANEXO_XI_URL)
            .set("User-Agent", "Money2026")
            .timeout(std::time::Duration::from_secs(30))
            .call()
            .map_err(|_| "Não foi possível baixar o Anexo XI.".to_string())?;
        response
            .into_reader()
            .read_to_end(&mut bytes)
            .map_err(|_| "Não foi possível ler o Anexo XI.".to_string())?;
    }
    let document = lopdf::Document::load_mem(&bytes)
        .map_err(|_| "Não foi possível ler o Anexo XI.".to_string())?;
    let page_count = document.get_pages().len() as u32;
    let pages: Vec<u32> = (1..=page_count).collect();
    let text = document
        .extract_text(&pages)
        .map_err(|_| "Não foi possível ler o Anexo XI.".to_string())?;
    // Códigos podem vir fatiados por espaços/quebras de coluna na extração.
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let codes: std::collections::HashSet<String> = money_core::extract_cnae_codes(&compact)
        .into_iter()
        .collect();
    if codes.is_empty() {
        return Err("Nenhum CNAE encontrado no Anexo XI.".to_string());
    }
    let _ = std::fs::create_dir_all(&app_dir);
    let mut sorted: Vec<String> = codes.iter().cloned().collect();
    sorted.sort();
    let cache_json = serde_json::json!({ "month": month_key, "cnaes": sorted }).to_string();
    let _ = std::fs::write(&cache_path, cache_json);
    Ok(codes)
}

fn check_cnpj_activities(
    app: &tauri::AppHandle,
    data: &money_core::CnpjData,
) -> money_core::ActivityCheck {
    let reference_month = current_month();
    let allowed = match allowed_mei_cnaes(app) {
        Ok(codes) => codes,
        Err(message) => {
            return money_core::ActivityCheck {
                ok: false,
                error: Some(message),
                checked_cnaes: Vec::new(),
                allowed_cnaes: Vec::new(),
                disallowed_cnaes: Vec::new(),
                all_allowed: false,
                reference_month,
            };
        }
    };
    let mut checked: Vec<String> = Vec::new();
    let primary = money_core::normalize_cnae_code(&data.cnae);
    if !primary.is_empty() {
        checked.push(primary);
    }
    for secondary in &data.secondary_cnaes {
        let code = money_core::normalize_cnae_code(&secondary.codigo);
        if !code.is_empty() && !checked.contains(&code) {
            checked.push(code);
        }
    }
    let allowed_list: Vec<String> = checked
        .iter()
        .filter(|code| allowed.contains(*code))
        .cloned()
        .collect();
    let disallowed: Vec<String> = checked
        .iter()
        .filter(|code| !allowed.contains(*code))
        .cloned()
        .collect();
    money_core::ActivityCheck {
        all_allowed: disallowed.is_empty(),
        ok: true,
        error: None,
        checked_cnaes: checked,
        allowed_cnaes: allowed_list,
        disallowed_cnaes: disallowed,
        reference_month,
    }
}

/// Consulta o CNPJ na BrasilAPI (dados da Receita) e confere os CNAEs
/// (principal + secundários) contra as ocupações permitidas ao MEI.
#[tauri::command]
fn lookup_cnpj(app: tauri::AppHandle, cnpj: String) -> Result<CnpjLookupResult, String> {
    let digits = money_core::normalize_cnpj(&cnpj)?;
    if !money_core::validate_cnpj(&digits) {
        return Err("CNPJ inválido".to_string());
    }
    let url = format!("https://brasilapi.com.br/api/cnpj/v1/{digits}");
    let body = match ureq::get(&url)
        .set("Accept", "application/json")
        .set("User-Agent", "Money2026")
        .timeout(std::time::Duration::from_secs(8))
        .call()
    {
        Ok(response) => response
            .into_string()
            .map_err(|_| "Resposta inválida do serviço de CNPJ".to_string())?,
        Err(ureq::Error::Status(404, _)) => {
            return Err("CNPJ não encontrado na Receita".to_string());
        }
        Err(ureq::Error::Status(code, _)) => {
            return Err(format!("Consulta de CNPJ indisponível (HTTP {code})"));
        }
        Err(_) => {
            return Err(
                "Não foi possível consultar o CNPJ. Verifique a conexão com a internet."
                    .to_string(),
            );
        }
    };
    let data = money_core::parse_brasilapi_json(&body)?;
    let activity_check = check_cnpj_activities(&app, &data);
    Ok(CnpjLookupResult {
        data,
        activity_check,
    })
}

#[tauri::command]
fn create_favorecido(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    favorecido: money_core::Favorecido,
) -> Result<money_db::FavorecidoRow, String> {
    lock_db(&state)?
        .create_favorecido(profile_id, &favorecido)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_favorecidos(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    active_only: Option<bool>,
) -> Result<Vec<money_db::FavorecidoRow>, String> {
    lock_db(&state)?
        .list_favorecidos(profile_id, active_only.unwrap_or(false))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_favorecido(
    state: tauri::State<'_, DbState>,
    favorecido_id: i64,
    favorecido: money_core::Favorecido,
) -> Result<money_db::FavorecidoRow, String> {
    lock_db(&state)?
        .update_favorecido(favorecido_id, &favorecido)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_favorecido(state: tauri::State<'_, DbState>, favorecido_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_favorecido(favorecido_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_catalog_item(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    item: money_core::CatalogItem,
) -> Result<money_db::CatalogItemRow, String> {
    lock_db(&state)?
        .create_catalog_item(profile_id, &item)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_catalog_items(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    active_only: Option<bool>,
) -> Result<Vec<money_db::CatalogItemRow>, String> {
    lock_db(&state)?
        .list_catalog_items(profile_id, active_only.unwrap_or(false))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_catalog_item(
    state: tauri::State<'_, DbState>,
    item_id: i64,
    item: money_core::CatalogItem,
) -> Result<money_db::CatalogItemRow, String> {
    lock_db(&state)?
        .update_catalog_item(item_id, &item)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_catalog_item(state: tauri::State<'_, DbState>, item_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_catalog_item(item_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_time_entry(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    entry: money_core::TimeEntry,
) -> Result<money_core::TimeEntry, String> {
    lock_db(&state)?
        .create_time_entry(profile_id, &entry)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_time_entries(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    unbilled_only: Option<bool>,
) -> Result<Vec<money_core::TimeEntry>, String> {
    lock_db(&state)?
        .list_time_entries(profile_id, unbilled_only.unwrap_or(false))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_time_entry(
    state: tauri::State<'_, DbState>,
    entry_id: i64,
    entry: money_core::TimeEntry,
) -> Result<money_core::TimeEntry, String> {
    lock_db(&state)?
        .update_time_entry(entry_id, &entry)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_time_entry(state: tauri::State<'_, DbState>, entry_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_time_entry(entry_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_invoice(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    header: money_db::InvoiceHeader,
    items: Vec<money_core::InvoiceItemSpec>,
) -> Result<money_db::InvoiceRow, String> {
    lock_db(&state)?
        .create_invoice(profile_id, &header, &items)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_invoices(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    favorecido_id: Option<i64>,
    doc_kind: Option<String>,
) -> Result<Vec<money_db::InvoiceRow>, String> {
    lock_db(&state)?
        .list_invoices(profile_id, favorecido_id, doc_kind.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_invoice(
    state: tauri::State<'_, DbState>,
    invoice_id: i64,
) -> Result<money_db::InvoiceRow, String> {
    lock_db(&state)?
        .get_invoice(invoice_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_invoice_header(
    state: tauri::State<'_, DbState>,
    invoice_id: i64,
    header: money_db::InvoiceHeader,
) -> Result<money_db::InvoiceRow, String> {
    lock_db(&state)?
        .update_invoice_header(invoice_id, &header)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn emit_invoice(
    state: tauri::State<'_, DbState>,
    invoice_id: i64,
) -> Result<money_db::InvoiceRow, String> {
    lock_db(&state)?
        .emit_invoice(invoice_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_invoice(
    state: tauri::State<'_, DbState>,
    invoice_id: i64,
) -> Result<money_db::InvoiceRow, String> {
    lock_db(&state)?
        .cancel_invoice(invoice_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_invoice(state: tauri::State<'_, DbState>, invoice_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_invoice(invoice_id)
        .map_err(|e| e.to_string())
}

/// Aprova um orçamento: vira fatura emitida (estoque + título a receber).
#[tauri::command]
fn approve_quote(
    state: tauri::State<'_, DbState>,
    quote_id: i64,
) -> Result<money_db::InvoiceRow, String> {
    lock_db(&state)?
        .approve_quote(quote_id)
        .map_err(|e| e.to_string())
}

/// Cancela um orçamento pendente (sem baixa de estoque/título).
#[tauri::command]
fn cancel_quote(
    state: tauri::State<'_, DbState>,
    quote_id: i64,
) -> Result<money_db::InvoiceRow, String> {
    lock_db(&state)?
        .cancel_quote(quote_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_card_invoices(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    account_id: Option<i64>,
) -> Result<Vec<money_db::CardInvoiceSummary>, String> {
    lock_db(&state)?
        .list_card_invoice_summaries(profile_id, account_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_card_purchase(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    purchase: money_db::CardPurchaseInput,
) -> Result<Vec<money_db::CardInvoiceSummary>, String> {
    lock_db(&state)?
        .create_card_purchase(profile_id, &purchase)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn pay_card_invoice(
    state: tauri::State<'_, DbState>,
    invoice_id: i64,
    bank_account_id: i64,
    paid_date: Option<String>,
) -> Result<money_db::CardInvoiceSummary, String> {
    lock_db(&state)?
        .pay_card_invoice(invoice_id, bank_account_id, paid_date.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_unlinked_transactions(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    account_id: i64,
) -> Result<Vec<money_db::TransactionRow>, String> {
    lock_db(&state)?
        .unlinked_outgoing_transactions(profile_id, account_id)
        .map_err(|e| e.to_string())
}

/// Relaciona um lançamento de saída já existente na conta ao pagamento da
/// fatura do cartão (alocando às parcelas em aberto).
#[tauri::command]
fn pay_card_invoice_with_transaction(
    state: tauri::State<'_, DbState>,
    invoice_id: i64,
    transaction_id: i64,
) -> Result<money_db::CardInvoiceSummary, String> {
    lock_db(&state)?
        .pay_card_invoice_with_transaction(invoice_id, transaction_id)
        .map_err(|e| e.to_string())
}

fn decimal_to_cents(text: &str) -> Option<i64> {
    let cleaned = text.trim().replace(',', ".");
    let (negative, body) = match cleaned.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, cleaned.strip_prefix('+').unwrap_or(cleaned.as_str())),
    };
    let (int_part, frac_part) = match body.split_once('.') {
        Some((i, f)) => (i, f),
        None => (body, ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return None;
    }
    if !int_part.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let mut cents: i64 = int_part.parse::<i64>().unwrap_or(0) * 100;
    let frac: String = frac_part.chars().take(2).collect();
    if !frac.is_empty() {
        cents += format!("{frac:0<2}").parse::<i64>().unwrap_or(0);
    }
    if frac_part.len() > 2 && frac_part.as_bytes()[2] >= b'5' {
        cents += 1;
    }
    Some(if negative { -cents } else { cents })
}

fn fetch_quote_cents(symbol: &str) -> Result<i64, String> {
    let url =
        format!("https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?interval=1d&range=1d");
    let response = ureq::get(&url)
        .set("User-Agent", "Money2026/1.1")
        .timeout(std::time::Duration::from_secs(8))
        .call()
        .map_err(|e| e.to_string())?;
    let body = response.into_string().map_err(|e| e.to_string())?;
    let value: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let price = value
        .pointer("/chart/result/0/meta/regularMarketPrice")
        .and_then(|v| v.as_number())
        .ok_or_else(|| "resposta sem preço".to_string())?;
    decimal_to_cents(&price.to_string()).ok_or_else(|| "preço inválido".to_string())
}

#[derive(Debug, Clone, Serialize)]
pub struct QuoteUpdate {
    pub asset_id: i64,
    pub ticker: String,
    pub price_cents: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuoteFailure {
    pub ticker: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuoteFetchResult {
    pub updated: Vec<QuoteUpdate>,
    pub failed: Vec<QuoteFailure>,
}

/// Atualiza as cotações dos ativos (exceto opções, cujo preço é o prêmio
/// manual) a partir do Yahoo Finance. O sufixo (`.SA` B3 / `-USD` cripto)
/// é acrescentado pelo código — o usuário digita só o ticker.
#[tauri::command]
fn fetch_investment_quotes(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
) -> Result<QuoteFetchResult, String> {
    let assets = {
        let db = lock_db(&state)?;
        db.list_investment_assets(profile_id, true)
            .map_err(|e| e.to_string())?
    };
    let mut updated = Vec::new();
    let mut failed = Vec::new();
    for row in &assets {
        if row.asset_class == "option" {
            continue;
        }
        let core_asset = money_core::InvestmentAsset {
            id: Some(row.id),
            ticker: row.ticker.clone(),
            asset_class: row.asset_class.clone(),
            name: row.name.clone(),
            indexator: row.indexator.clone(),
            contracted_rate: row.contracted_rate.clone(),
            current_price_cents: row.current_price_cents,
            option_type: row.option_type.clone(),
            underlying_ticker: row.underlying_ticker.clone(),
            strike_price_cents: row.strike_price_cents,
            expiry_date: row.expiry_date.clone(),
            active: row.active,
        };
        let symbol = money_core::quote_symbol(&core_asset);
        match fetch_quote_cents(&symbol) {
            Ok(cents) if cents > 0 => {
                lock_db(&state)?
                    .set_asset_current_price(row.id, cents)
                    .map_err(|e| e.to_string())?;
                updated.push(QuoteUpdate {
                    asset_id: row.id,
                    ticker: row.ticker.clone(),
                    price_cents: cents,
                });
            }
            Ok(_) => failed.push(QuoteFailure {
                ticker: row.ticker.clone(),
                error: "preço zero/inválido".to_string(),
            }),
            Err(e) => failed.push(QuoteFailure {
                ticker: row.ticker.clone(),
                error: e,
            }),
        }
    }
    Ok(QuoteFetchResult { updated, failed })
}

#[derive(Debug, Clone, Serialize)]
pub struct PayoffPoint {
    pub ticker: String,
    pub option_type: String,
    pub underlying: String,
    pub strike_cents: i64,
    pub expiry_date: String,
    pub qty_milli: i64,
    pub avg_premium_cents: i64,
    pub spot_cents: Option<i64>,
    pub spot_symbol: String,
}

/// Posições em opções (qty > 0) com spot do ativo-objeto para o gráfico de
/// payoff da tela Início: usa a cotação cadastrada do objeto ou busca ao vivo.
#[tauri::command]
fn option_payoff_data(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
) -> Result<Vec<PayoffPoint>, String> {
    let portfolio = {
        let db = lock_db(&state)?;
        db.investment_portfolio(profile_id)
            .map_err(|e| e.to_string())?
    };
    let mut points = Vec::new();
    for pos in &portfolio.positions {
        if pos.asset_class != "option" || pos.qty_milli <= 0 {
            continue;
        }
        let synthetic = money_core::InvestmentAsset {
            id: None,
            ticker: pos.underlying_ticker.clone(),
            asset_class: "stock".to_string(),
            name: String::new(),
            indexator: "prefixado".to_string(),
            contracted_rate: "0".to_string(),
            current_price_cents: None,
            option_type: String::new(),
            underlying_ticker: String::new(),
            strike_price_cents: 0,
            expiry_date: String::new(),
            active: true,
        };
        let spot_symbol = money_core::quote_symbol(&synthetic);
        let mut spot = portfolio
            .positions
            .iter()
            .find(|p| p.ticker.eq_ignore_ascii_case(&pos.underlying_ticker))
            .and_then(|p| p.current_price_cents)
            .filter(|c| *c > 0);
        if spot.is_none() {
            spot = fetch_quote_cents(&spot_symbol).ok().filter(|c| *c > 0);
        }
        points.push(PayoffPoint {
            ticker: pos.ticker.clone(),
            option_type: pos.option_type.clone(),
            underlying: pos.underlying_ticker.clone(),
            strike_cents: pos.strike_price_cents,
            expiry_date: pos.expiry_date.clone(),
            qty_milli: pos.qty_milli,
            avg_premium_cents: (pos.avg_cost_milli_cents + 500) / 1000,
            spot_cents: spot,
            spot_symbol,
        });
    }
    Ok(points)
}

#[tauri::command]
fn create_investment_asset(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    asset: money_core::InvestmentAsset,
) -> Result<money_db::InvestmentAssetRow, String> {
    lock_db(&state)?
        .create_investment_asset(profile_id, &asset)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_investment_assets(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    active_only: Option<bool>,
) -> Result<Vec<money_db::InvestmentAssetRow>, String> {
    lock_db(&state)?
        .list_investment_assets(profile_id, active_only.unwrap_or(false))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_investment_asset(
    state: tauri::State<'_, DbState>,
    asset_id: i64,
    asset: money_core::InvestmentAsset,
) -> Result<money_db::InvestmentAssetRow, String> {
    lock_db(&state)?
        .update_investment_asset(asset_id, &asset)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_investment_asset(state: tauri::State<'_, DbState>, asset_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_investment_asset(asset_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_investment_event(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    event: money_core::InvestmentEvent,
) -> Result<(money_db::InvestmentEventRow, bool), String> {
    lock_db(&state)?
        .create_investment_event(profile_id, &event)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_investment_events(
    state: tauri::State<'_, DbState>,
    asset_id: i64,
) -> Result<Vec<money_db::InvestmentEventRow>, String> {
    lock_db(&state)?
        .list_investment_events(asset_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_investment_event(state: tauri::State<'_, DbState>, event_id: i64) -> Result<(), String> {
    lock_db(&state)?
        .delete_investment_event(event_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn investment_portfolio(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
) -> Result<money_db::PortfolioSummary, String> {
    lock_db(&state)?
        .investment_portfolio(profile_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_budget(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    year: i64,
    month: i64,
    category_id: i64,
    planned: i64,
) -> Result<(), String> {
    lock_db(&state)?
        .set_budget(profile_id, year, month, category_id, planned)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_annual_budget(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    year: i64,
    category_id: i64,
    annual_planned: i64,
) -> Result<(), String> {
    lock_db(&state)?
        .set_annual_budget(profile_id, year, category_id, annual_planned)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn budget_report(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    year: i64,
    month: i64,
    kind: String,
) -> Result<Vec<money_db::BudgetLine>, String> {
    lock_db(&state)?
        .budget_report(profile_id, year, month, &kind)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn invoice_pix_payload(
    state: tauri::State<'_, DbState>,
    invoice_id: i64,
) -> Result<Option<String>, String> {
    lock_db(&state)?
        .pix_payload_for_invoice(invoice_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn customer_statement(
    state: tauri::State<'_, DbState>,
    profile_id: Option<i64>,
    favorecido_id: i64,
) -> Result<money_db::CustomerStatement, String> {
    lock_db(&state)?
        .customer_statement(profile_id, favorecido_id)
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let path = database_path(app.handle())?;
            let db = Db::open(path.to_str().ok_or("caminho do banco inválido")?)
                .map_err(|e| format!("não foi possível abrir o banco: {e}"))?;
            app.manage(DbState {
                db: Mutex::new(db),
                session: Mutex::new(None),
            });
            app.manage(UpdateState(Mutex::new(None)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_status,
            auth_status,
            register_user,
            login_user,
            reset_password,
            change_password,
            lock_session,
            check_for_update,
            install_pending_update,
            create_profile,
            update_profile,
            delete_profile,
            list_profiles,
            mei_report,
            mei_caderno,
            mei_das,
            mei_export_csv,
            save_mei_csv,
            export_reports_pdf,
            lookup_cnpj,
            create_favorecido,
            list_favorecidos,
            update_favorecido,
            delete_favorecido,
            create_catalog_item,
            list_catalog_items,
            update_catalog_item,
            delete_catalog_item,
            create_time_entry,
            list_time_entries,
            update_time_entry,
            delete_time_entry,
            create_invoice,
            list_invoices,
            get_invoice,
            update_invoice_header,
            emit_invoice,
            cancel_invoice,
            delete_invoice,
            approve_quote,
            cancel_quote,
            invoice_pix_payload,
            list_card_invoices,
            create_card_purchase,
            pay_card_invoice,
            list_unlinked_transactions,
            pay_card_invoice_with_transaction,
            create_investment_asset,
            list_investment_assets,
            update_investment_asset,
            delete_investment_asset,
            create_investment_event,
            list_investment_events,
            delete_investment_event,
            investment_portfolio,
            fetch_investment_quotes,
            option_payoff_data,
            set_budget,
            set_annual_budget,
            budget_report,
            customer_statement,
            create_account,
            list_accounts,
            update_account,
            delete_account,
            list_categories,
            create_category,
            update_category,
            delete_category,
            account_balances,
            create_transaction,
            list_transactions,
            update_transaction,
            delete_transaction,
            create_title,
            list_titles,
            update_title,
            delete_title,
            settle_title,
            unsettle_transaction,
            preview_import,
            commit_import,
            preview_nfe_import,
            commit_nfe_import,
            create_backup,
            list_backups,
            restore_backup,
            reconciliation_summary,
            start_reconcile_session,
            reconcile_up_to,
            close_reconcile_session,
            reopen_reconcile_session,
            set_reconciled,
            list_reconcile_sessions,
        ])
        .run(tauri::generate_context!())
        .expect("erro ao executar o Money 2026");
}
