use std::{collections::{HashMap, HashSet}, time::Duration, path::{Path, PathBuf}, io::Read,
    sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering}}};
use anyhow::{anyhow, bail, Context, Result};
use reqwest::{blocking::{Client, Response}, redirect::Policy, Url};
use serde::{de::DeserializeOwned, Serialize, Deserialize};
use serde_json::json;
use crate::post_priority::{self, ComposePriority};
use crate::{upload_stream::{self, ProgressSink}, model::{Channel, ChannelMember, Team, Post, PostsPage, Preference, User, UserStatus, SidebarCategory, OrderedSidebarCategories, FollowedThread, FollowedThreadsPage, CustomEmoji, ChannelBookmark, ScheduledPost, FileInfo}};

/// Build a single atomic category update without dropping server-owned
/// fields (sorting options, etc.) or changing unrelated assignments.
fn sidebar_move_body(current: &serde_json::Value, channel_id: &str,
    target_id: &str) -> Result<Vec<serde_json::Value>> {
    safe_file_id(channel_id)?;
    safe_file_id(target_id)?;
    let mut categories = current.get("categories")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| anyhow!("Сервер вернул некорректный список категорий"))?
        .clone();
    if categories.is_empty() || categories.len() > 256 {
        bail!("Некорректное количество категорий");
    }
    let order: Vec<&str> = current.get("order")
        .and_then(serde_json::Value::as_array)
        .map(|items| items.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    categories.sort_by_key(|cat| {
        order.iter().position(|id| Some(*id) == cat.get("id")
            .and_then(serde_json::Value::as_str)).unwrap_or(usize::MAX)
    });
    let target_exists = categories.iter().any(|cat| {
        cat.get("id").and_then(serde_json::Value::as_str) == Some(target_id)
            && matches!(cat.get("type").and_then(serde_json::Value::as_str),
                Some("custom" | "channels"))
    });
    if !target_exists {
        bail!("Выбранная категория недоступна для перемещения");
    }

    let mut found = false;
    let mut same_destination = false;
    for cat in &categories {
        let ids = cat.get("channel_ids").and_then(serde_json::Value::as_array)
            .ok_or_else(|| anyhow!("Сервер вернул категорию без списка каналов"))?;
        if ids.len() > 4096 { bail!("Слишком много каналов в категории"); }
        if ids.iter().any(|id| id.as_str() == Some(channel_id)) {
            let kind = cat.get("type").and_then(serde_json::Value::as_str).unwrap_or("");
            if !matches!(kind, "custom" | "channels" | "favorites") {
                bail!("Серверная категория не позволяет перемещать этот канал");
            }
            found = true;
            if cat.get("id").and_then(serde_json::Value::as_str) == Some(target_id) {
                same_destination = true;
            }
        }
    }
    if !found { bail!("Канал не найден в категориях текущей команды"); }
    if same_destination { return Ok(categories); }

    for cat in &mut categories {
        let ids = cat.get_mut("channel_ids")
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| anyhow!("Категория не содержит список каналов"))?;
        ids.retain(|id| id.as_str() != Some(channel_id));
    }
    let target = categories.iter_mut().find(|cat|
        cat.get("id").and_then(serde_json::Value::as_str) == Some(target_id))
        .ok_or_else(|| anyhow!("Категория назначения не найдена"))?;
    let ids = target.get_mut("channel_ids")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| anyhow!("Категория назначения повреждена"))?;
    if ids.len() >= 4096 { bail!("Категория назначения заполнена"); }
    ids.push(serde_json::Value::String(channel_id.to_owned()));
    Ok(categories)
}



/// Move one channel across two editable categories, inserting it precisely
/// before/after the target or at the end when dropped on the category title.
/// Operates only on a newly-read server snapshot; unrelated fields survive.
fn sidebar_cross_drop_body(current: &serde_json::Value, source_category: &str,
    target_category: &str, channel_id: &str, anchor_id: Option<&str>, before: bool)
    -> Result<Vec<serde_json::Value>> {
    safe_file_id(source_category)?;
    safe_file_id(target_category)?;
    safe_file_id(channel_id)?;
    if source_category == target_category {
        bail!("Перемещение должно происходить между разными категориями");
    }
    if let Some(anchor) = anchor_id {
        safe_file_id(anchor)?;
        if anchor == channel_id { bail!("Нельзя переместить канал на самого себя"); }
    }
    let list = current.get("categories").and_then(serde_json::Value::as_array)
        .ok_or_else(|| anyhow!("Отсутствуют категории"))?;
    if list.is_empty() || list.len() > 256 { bail!("Некорректное количество категорий"); }
    let from = list.iter().find(|cat| cat.get("id").and_then(serde_json::Value::as_str)
        == Some(source_category)).ok_or_else(|| anyhow!("Исходная категория отсутствует"))?;
    if !matches!(from.get("type").and_then(serde_json::Value::as_str),
        Some("channels" | "custom")) {
        bail!("Перенос из этой категории запрещён");
    }
    let source_ids = from.get("channel_ids").and_then(serde_json::Value::as_array)
        .ok_or_else(|| anyhow!("Нет исходных каналов"))?;
    if source_ids.len() > 4096 ||
        source_ids.iter().filter(|x| x.as_str() == Some(channel_id)).count() != 1 {
        bail!("Исходный канал отсутствует или повторяется");
    }
    let dest = list.iter().find(|cat| cat.get("id").and_then(serde_json::Value::as_str)
        == Some(target_category)).ok_or_else(|| anyhow!("Категория назначения отсутствует"))?;
    if !matches!(dest.get("type").and_then(serde_json::Value::as_str),
        Some("channels" | "custom")) {
        bail!("Недоступная категория назначения");
    }
    let dest_ids = dest.get("channel_ids").and_then(serde_json::Value::as_array)
        .ok_or_else(|| anyhow!("Нет списка каналов назначения"))?;
    if dest_ids.len() >= 4096 || dest_ids.iter().any(|x| x.as_str().is_none()) {
        bail!("Некорректная категория назначения");
    }
    if let Some(anchor) = anchor_id {
        if dest_ids.iter().filter(|x| x.as_str() == Some(anchor)).count() != 1 {
            bail!("Канал назначения больше не находится в категории");
        }
    }
    // Existing helper checks all memberships, managed categories and the
    // current server order. It appends the moved channel to the destination.
    let mut categories = sidebar_move_body(current, channel_id, target_category)?;
    let destination = categories.iter_mut().find(|cat|
        cat.get("id").and_then(serde_json::Value::as_str) == Some(target_category))
        .ok_or_else(|| anyhow!("Назначение не найдено после перемещения"))?;
    let ids = destination.get_mut("channel_ids")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| anyhow!("Нет списка каналов назначения"))?;
    if let Some(anchor) = anchor_id {
        let moved = ids.iter().position(|x| x.as_str() == Some(channel_id))
            .ok_or_else(|| anyhow!("Канал не перемещён"))?;
        ids.remove(moved);
        let offset = ids.iter().position(|x| x.as_str() == Some(anchor))
            .ok_or_else(|| anyhow!("Канал назначения не найден"))?;
        ids.insert(offset + usize::from(!before),
            serde_json::Value::String(channel_id.to_owned()));
    }
    destination["sorting"] = json!("manual");
    Ok(categories)
}

/// Reorder a channel within a user-owned or built-in editable category.
/// Use the server's freshly fetched category array and preserve every
/// unfamiliar property on every category (including managed categories).
/// A manual move explicitly changes this category's sorting to "manual".
fn sidebar_reorder_channel_body(current: &serde_json::Value,
    category_id: &str, channel_id: &str, direction: i8)
    -> Result<Vec<serde_json::Value>> {
    safe_file_id(category_id)?;
    safe_file_id(channel_id)?;
    if !matches!(direction, -2 | -1 | 1 | 2) {
        bail!("Некорректное направление перемещения");
    }
    let categories = current.get("categories")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| anyhow!("Сервер не вернул категории"))?;
    if categories.is_empty() || categories.len() > 256 {
        bail!("Некорректное количество категорий");
    }
    let mut sorted = categories.clone();
    let order: Vec<&str> = current.get("order")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    sorted.sort_by_key(|category| {
        order.iter().position(|id| Some(*id) ==
            category.get("id").and_then(serde_json::Value::as_str))
            .unwrap_or(usize::MAX)
    });
    let category = sorted.iter_mut().find(|cat|
        cat.get("id").and_then(serde_json::Value::as_str) == Some(category_id))
        .ok_or_else(|| anyhow!("Категория не найдена"))?;
    let kind = category.get("type").and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if !matches!(kind, "custom" | "channels" | "favorites") {
        bail!("Порядок каналов этой категории управляется сервером");
    }
    let ids = category.get_mut("channel_ids")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| anyhow!("Категория не содержит список каналов"))?;
    if ids.len() < 2 || ids.len() > 4096 {
        bail!("Недостаточное или некорректное число каналов");
    }
    if ids.iter().any(|id| id.as_str().is_none()) {
        bail!("Некорректный список каналов");
    }
    let matches: Vec<usize> = ids.iter().enumerate()
        .filter_map(|(index, id)| (id.as_str() == Some(channel_id)).then_some(index))
        .collect();
    if matches.len() != 1 { bail!("Канал не найден или повторяется в категории"); }
    let from = matches[0];
    let to = match direction {
        -2 => 0,
        -1 => from.checked_sub(1)
            .ok_or_else(|| anyhow!("Канал уже в начале"))?,
        1 => from.checked_add(1).filter(|n| *n < ids.len())
            .ok_or_else(|| anyhow!("Канал уже в конце"))?,
        2 => ids.len() - 1,
        _ => unreachable!(),
    };
    if to == from { bail!("Канал уже на выбранной позиции"); }
    let moved = ids.remove(from);
    ids.insert(to, moved);
    category["sorting"] = json!("manual");
    Ok(sorted)
}


/// Insert one known channel before or after another in the SAME editable
/// sidebar category. This is the single server write performed after a drag
/// release; never update local category order while pointer is moving.
fn sidebar_drop_channel_body(current: &serde_json::Value,
    category_id: &str, source_id: &str, target_id: &str,
    before: bool) -> Result<Vec<serde_json::Value>> {
    safe_file_id(category_id)?;
    safe_file_id(source_id)?;
    safe_file_id(target_id)?;
    if source_id == target_id { bail!("Нельзя перенести канал на самого себя"); }
    let raw = current.get("categories").and_then(serde_json::Value::as_array)
        .ok_or_else(|| anyhow!("Категории Mattermost недоступны"))?;
    if raw.is_empty() || raw.len() > 256 { bail!("Некорректный список категорий"); }
    let mut categories = raw.clone();
    let order: Vec<&str> = current.get("order")
        .and_then(serde_json::Value::as_array)
        .map(|value| value.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    categories.sort_by_key(|cat| order.iter().position(|id| Some(*id) ==
        cat.get("id").and_then(serde_json::Value::as_str))
        .unwrap_or(usize::MAX));
    let category = categories.iter_mut()
        .find(|item| item.get("id").and_then(serde_json::Value::as_str) == Some(category_id))
        .ok_or_else(|| anyhow!("Категория не найдена"))?;
    if !matches!(category.get("type").and_then(serde_json::Value::as_str),
        Some("custom" | "channels" | "favorites")) {
        bail!("Перетаскивание в управляемой категории запрещено");
    }
    let list = category.get_mut("channel_ids")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| anyhow!("Сервер вернул категорию без каналов"))?;
    if list.len() < 2 || list.len() > 4096 ||
        list.iter().any(|id| id.as_str().is_none()) {
        bail!("Некорректный список каналов");
    }
    let find_exact = |name: &str| -> Result<usize> {
        let positions: Vec<usize> = list.iter().enumerate()
            .filter_map(|(index, item)| (item.as_str() == Some(name)).then_some(index))
            .collect();
        if positions.len() != 1 {
            bail!("Канал отсутствует или повторяется в категории");
        }
        Ok(positions[0])
    };
    let from = find_exact(source_id)?;
    let _ = find_exact(target_id)?;
    let moved = list.remove(from);
    let target = list.iter().position(|id| id.as_str() == Some(target_id))
        .ok_or_else(|| anyhow!("Канал назначения изменился"))?;
    let insert_at = target + usize::from(!before);
    list.insert(insert_at, moved);
    if insert_at == from { bail!("Порядок каналов не изменился"); }
    category["sorting"] = json!("manual");
    Ok(categories)
}

/// Set a single category's sorting mode while leaving all server-provided
/// fields, channel memberships and other categories untouched.
fn sidebar_sort_body(current: &serde_json::Value, category_id: &str,
    sorting: &str) -> Result<Vec<serde_json::Value>> {
    safe_file_id(category_id)?;
    if !matches!(sorting, "manual" | "alpha" | "recent") {
        bail!("Неподдерживаемый способ сортировки");
    }
    let categories = current.get("categories")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| anyhow!("Сервер не вернул категории"))?;
    if categories.is_empty() || categories.len() > 256 {
        bail!("Некорректное количество категорий");
    }
    let mut result = categories.clone();
    let order: Vec<&str> = current.get("order")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    result.sort_by_key(|category| order.iter().position(|id| Some(*id) ==
        category.get("id").and_then(serde_json::Value::as_str))
        .unwrap_or(usize::MAX));
    let category = result.iter_mut().find(|cat|
        cat.get("id").and_then(serde_json::Value::as_str) == Some(category_id))
        .ok_or_else(|| anyhow!("Категория не найдена"))?;
    let kind = category.get("type").and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if !matches!(kind, "custom" | "channels" | "favorites" | "direct_messages") {
        bail!("Изменение сортировки этой категории запрещено");
    }
    if kind == "direct_messages" && sorting == "manual" {
        bail!("Личные сообщения поддерживают сортировку по имени и активности");
    }
    if category.get("channel_ids")
        .and_then(serde_json::Value::as_array).is_none_or(|ids| ids.len() > 4096) {
        bail!("Некорректный список каналов");
    }
    category["sorting"] = json!(sorting);
    Ok(result)
}

/// Mattermost's order endpoint requires every category ID, including built-ins.
/// Only user-owned categories may be moved; preserve all other IDs verbatim.
fn sidebar_reordered_ids(ordered: &OrderedSidebarCategories, id: &str,
    offset: i8) -> Result<Vec<String>> {
    if !matches!(offset, -1 | 1) { bail!("Неверное направление перемещения"); }
    if ordered.categories.is_empty() || ordered.categories.len() > 256 {
        bail!("Некорректный список категорий");
    }
    if !ordered.categories.iter().any(|cat| cat.id == id && cat.kind == "custom") {
        bail!("Перемещать можно только личную категорию");
    }
    let ids: HashSet<&str> = ordered.categories.iter().map(|c| c.id.as_str()).collect();
    let mut seen = HashSet::<String>::new();
    let mut order = Vec::new();
    for category_id in &ordered.order {
        if ids.contains(category_id.as_str()) && seen.insert(category_id.clone()) {
            order.push(category_id.clone());
        }
    }
    for category in &ordered.categories {
        if seen.insert(category.id.clone()) { order.push(category.id.clone()); }
    }
    let index = order.iter().position(|cat| cat == id)
        .ok_or_else(|| anyhow!("Категория отсутствует в порядке разделов"))?;
    let neighbor = if offset < 0 { index.checked_sub(1) }
        else { index.checked_add(1).filter(|pos| *pos < order.len()) }
        .ok_or_else(|| anyhow!("Категория уже находится на границе списка"))?;
    order.swap(index, neighbor);
    Ok(order)
}

fn valid_category_title(title: &str) -> Result<&str> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 64
        || title.chars().any(char::is_control) {
        bail!("Название категории должно содержать от 1 до 64 символов без переносов строк");
    }
    Ok(title)
}

fn renamed_sidebar_body(user_id: &str, team_id: &str,
    current: &SidebarCategory, title: &str) -> Result<serde_json::Value> {
    if current.kind != "custom" {
        bail!("Изменять название можно только у собственных категорий");
    }
    let title = valid_category_title(title)?;
    let mut body = sidebar_collapse_body(user_id, team_id, current, current.collapsed)?;
    body["display_name"] = json!(title);
    Ok(body)
}

fn sidebar_collapse_body(user_id: &str, team_id: &str,
    category: &SidebarCategory, collapsed: bool) -> Result<serde_json::Value> {
    safe_file_id(user_id)?;
    safe_file_id(team_id)?;
    safe_file_id(&category.id)?;
    if category.channel_ids.len() > 4096 {
        bail!("Слишком много каналов в категории");
    }
    Ok(json!({
        "id": category.id,
        "user_id": user_id,
        "team_id": team_id,
        "display_name": category.display_name,
        "type": category.kind,
        "channel_ids": category.channel_ids,
        "sorting": category.sorting,
        "collapsed": collapsed
    }))
}

pub(crate) const FOLLOWED_THREADS_PAGE_SIZE: usize = 40;
pub(crate) const FOLLOWED_THREADS_MAX_PAGES: usize = 6;

fn validate_followed_page(page: usize) -> Result<()> {
    if page >= FOLLOWED_THREADS_MAX_PAGES {
        bail!("Достигнут предел загрузки отслеживаемых обсуждений");
    }
    Ok(())
}

#[derive(Clone)]
pub enum Authentication {
    Token(String),
    Password { login: String, password: String, otp: String },
}


#[derive(Deserialize)]
struct UploadResponse { file_infos: Vec<UploadedFile> }

#[derive(Deserialize)]
struct UploadedFile { id: String }

#[derive(Deserialize)]
struct FileDetails { name: String }

fn emoji_name(value: &str) -> Result<&str> {
    let value = value.trim().trim_matches(':');
    if value.is_empty() || value.len() > 64 ||
        !value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'+') {
        bail!("Некорректное имя эмодзи");
    }
    Ok(value)
}

fn validate_bookmark(name: &str, link: &str) -> Result<()> {
    let name = name.trim();
    let link = link.trim();
    if name.is_empty() || name.chars().count() > 64 {
        bail!("Название закладки должно содержать от 1 до 64 символов");
    }
    if link.is_empty() || link.chars().count() > 1024 {
        bail!("Адрес закладки должен содержать от 1 до 1024 символов");
    }
    let url = reqwest::Url::parse(link).context("Некорректная ссылка на закладку")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none()
        || !url.username().is_empty() || url.password().is_some() {
        bail!("Закладка должна вести на HTTP(S)-ссылку без встроенного логина и пароля");
    }
    Ok(())
}

fn scheduled_edit_body(post: &ScheduledPost, message: &str, scheduled_at: i64)
    -> Result<serde_json::Value> {
    safe_file_id(&post.id)?;
    safe_file_id(&post.user_id)?;
    safe_file_id(&post.channel_id)?;
    if !post.root_id.is_empty() { safe_file_id(&post.root_id)?; }
    if !post.can_edit_as_text() {
        bail!("Редактирование вложений, повторяющихся и специальных сообщений пока не поддерживается");
    }
    let message = message.trim();
    if message.is_empty() || message.len() > 16 * 1024 {
        bail!("Сообщение должно содержать от 1 до 16 КиБ");
    }
    let now = chrono::Utc::now().timestamp_millis();
    if scheduled_at < now + 60_000 || scheduled_at > now + 365_i64 * 86_400_000 {
        bail!("Время отправки должно быть минимум через минуту и не далее чем через год");
    }
    let mut payload = serde_json::to_value(post).context("Ошибка подготовки изменений")?;
    payload["message"] = serde_json::Value::String(message.to_owned());
    payload["scheduled_at"] = serde_json::json!(scheduled_at);
    Ok(payload)
}

const MAX_FILES_PER_POST: usize = 5;
const MAX_FILE_SIZE: u64 = 200 * 1024 * 1024;

fn validate_attachment_paths(paths: &[PathBuf]) -> Result<()> {
    if paths.is_empty() || paths.len() > MAX_FILES_PER_POST {
        bail!("Для одного сообщения выбери от 1 до 5 вложений");
    }
    let mut unique = HashSet::new();
    for path in paths {
        if !unique.insert(path) { bail!("Один файл нельзя прикрепить дважды"); }
        let meta = std::fs::metadata(path)
            .context("Не удалось прочитать сведения о вложении")?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_FILE_SIZE {
            bail!("Вложение должно быть непустым файлом размером до 200 МиБ");
        }
    }
    Ok(())
}

fn safe_file_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        bail!("Некорректный идентификатор вложения");
    }
    Ok(())
}

#[derive(Clone)]
pub struct Api {
    base: String,
    client: Client,
    token: String,
    pub me: User,
    login_session: bool,
    user_cache: HashMap<String, String>,
}

fn normalize_base(raw: &str) -> Result<String> {
    let url = Url::parse(raw.trim()).context("Укажите полный адрес сервера, например https://chat.example.com")?;
    let host = url.host_str().ok_or_else(|| anyhow!("Адрес сервера должен содержать имя хоста"))?;
    let localhost = ["localhost", "127.0.0.1", "::1"].contains(&host);
    if url.scheme() != "https" && !(localhost && url.scheme() == "http") {
        bail!("Для подключения требуется HTTPS (HTTP разрешён только для localhost)");
    }
    if !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
        bail!("Адрес не должен содержать логин, пароль, параметры или фрагмент");
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn response_ok(response: Response) -> Result<Response> {
    if response.status().is_success() { return Ok(response); }
    let status = response.status();
    let detail = response.text().unwrap_or_default();
    let detail = serde_json::from_str::<serde_json::Value>(&detail).ok()
        .and_then(|v| v.get("message").and_then(|s| s.as_str()).map(str::to_owned))
        .unwrap_or_else(|| "Сервер отклонил запрос".to_owned());
    bail!("HTTP {status}: {}", detail.chars().take(220).collect::<String>())
}

fn merged_channel_notify_props(original: &HashMap<String, String>,
    desktop: &str, email: &str, push: &str, ignore_mentions: &str)
    -> Result<HashMap<String, String>> {
    if !matches!(desktop, "all" | "mention" | "none" | "default")
        || !matches!(email, "true" | "false" | "default")
        || !matches!(push, "all" | "mention" | "none" | "default")
        || !matches!(ignore_mentions, "true" | "false" | "default") {
        bail!("Некорректные параметры уведомлений канала");
    }
    if original.len() > 30 || original.iter().any(|(k,v)|
        k.len() > 100 || v.len() > 2048) {
        bail!("Некорректный размер настроек канала");
    }
    let mut props = original.clone();
    props.insert("desktop".into(), desktop.into());
    props.insert("email".into(), email.into());
    props.insert("push".into(), push.into());
    props.insert("ignore_channel_mentions".into(), ignore_mentions.into());
    Ok(props)
}

/// Whitelist values before sending any account changes, and retain
/// unknown server-owned notification keys across a partial update.
fn merged_notify_props(original: &HashMap<String, String>, desktop: &str,
    email: &str, push: &str) -> Result<HashMap<String, String>> {
    if !matches!(desktop, "all" | "mention" | "none")
        || !matches!(email, "true" | "false")
        || !matches!(push, "all" | "mention" | "none") {
        bail!("Некорректные параметры уведомлений");
    }
    // Bound untrusted server property count and values to avoid sending back
    // an unexpectedly large map; never send credentials/other user fields.
    if original.len() > 80 || original.iter().any(|(k,v)|
        k.len() > 100 || v.len() > 2048) {
        bail!("Слишком большой набор настроек уведомлений");
    }
    let mut combined = original.clone();
    combined.insert("desktop".into(), desktop.into());
    combined.insert("email".into(), email.into());
    combined.insert("push".into(), push.into());
    Ok(combined)
}

impl Api {
    pub fn connect(base: &str, auth: Authentication) -> Result<Self> {
        let base = normalize_base(base)?;
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(Policy::none())
            .build().context("Не удалось создать HTTPS-клиент")?;
        let login_session = matches!(&auth, Authentication::Password { .. });
        let token = match auth {
            Authentication::Token(token) => {
                if token.trim().is_empty() { bail!("Токен пустой"); }
                token.trim().to_owned()
            }
            Authentication::Password { login, password, otp } => {
                if login.is_empty() || password.is_empty() { bail!("Укажите логин и пароль"); }
                let mut body = json!({"login_id": login, "password": password});
                if !otp.is_empty() { body["token"] = json!(otp); }
                let response = client.post(format!("{base}/api/v4/users/login"))
                    .json(&body).send().context("Ошибка соединения при входе")?;
                // Mattermost requests TOTP only after verifying the initial credentials.
                // Do not confuse a bad password with a required second factor.
                if !response.status().is_success() && otp.is_empty() {
                    let status = response.status();
                    let body = response.text().unwrap_or_default();
                    let parsed = serde_json::from_str::<serde_json::Value>(&body).ok();
                    let code = parsed.as_ref().and_then(|v| v.get("id"))
                        .and_then(|v| v.as_str()).unwrap_or_default().to_ascii_lowercase();
                    let message = parsed.as_ref().and_then(|v| v.get("message"))
                        .and_then(|v| v.as_str()).unwrap_or_default();
                    if code.contains("mfa") || code.contains("totp")
                        || message.to_ascii_lowercase().contains("multi-factor") {
                        bail!("MFA_REQUIRED");
                    }
                    bail!("HTTP {status}: {}", message.chars().take(200).collect::<String>());
                }
                let response = response_ok(response)?;
                response.headers().get("Token")
                    .and_then(|t| t.to_str().ok())
                    .map(str::to_owned)
                    .ok_or_else(|| anyhow!("Сервер не вернул заголовок Token"))?
            }
        };
        let me: User = response_ok(client.get(format!("{base}/api/v4/users/me"))
            .bearer_auth(&token).send().context("Не удалось проверить авторизацию")?)?
            .json().context("Неверный формат ответа users/me")?;
        let mut user_cache = HashMap::new();
        user_cache.insert(me.id.clone(), me.label());
        Ok(Self { base, client, token, me, login_session, user_cache })
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/v4{}", self.base, path)
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        response_ok(self.client.get(self.url(path)).bearer_auth(&self.token)
            .send().context("Нет соединения с Mattermost")?)?
            .json().context("Сервер вернул неожиданный JSON")
    }

    fn post_json<T: DeserializeOwned, B: Serialize>(&self, path: &str, body: &B) -> Result<T> {
        response_ok(self.client.post(self.url(path)).bearer_auth(&self.token)
            .json(body).send().context("Нет соединения с Mattermost")?)?
            .json().context("Сервер вернул неожиданный JSON")
    }

    pub fn channels(&mut self) -> Result<Vec<Channel>> {
        let mut channels: Vec<Channel> = self.get("/users/me/channels")?;
        // Direct-message channel IDs include both user IDs. Resolve them in one request.
        let mut peers = HashSet::new();
        for channel in &channels {
            if channel.kind == "D" {
                for id in channel.name.split("__") {
                    if id != self.me.id && !self.user_cache.contains_key(id) { peers.insert(id.to_owned()); }
                }
            }
        }
        self.resolve_users(peers)?;
        channels.sort_by_key(|c| (c.kind == "D", c.display_name.to_lowercase(), c.name.to_lowercase()));
        Ok(channels)
    }

    pub fn posts(&mut self, channel_id: &str) -> Result<Vec<Post>> {
        self.posts_page(channel_id, 0).map(|(posts, _)| posts)
    }

    pub fn posts_page(&mut self, channel_id: &str, page_number: usize)
        -> Result<(Vec<Post>, bool)> {
        safe_file_id(channel_id)?;
        // Bound requests per active channel, not the local in-memory window.
        if page_number > 100 { bail!("Превышен предел страниц истории"); }
        let page: PostsPage = self.get(
            &format!("/channels/{channel_id}/posts?page={page_number}&per_page=60")
        )?;
        // Some API pages contain only replies. The worker can advance past
        // them instead of incorrectly treating them as the beginning of history.
        let possibly_more = page.order.len() >= 60;
        let result: Vec<Post> = page.chronological().into_iter()
            .filter(Post::is_channel_root).collect();
        self.resolve_post_authors(&result)?;
        Ok((result, possibly_more))
    }

    pub fn posts_around(&mut self, channel_id: &str, post_id: &str) -> Result<Vec<Post>> {
        safe_file_id(channel_id)?;
        safe_file_id(post_id)?;
        let before: PostsPage = self.get(
            &format!("/channels/{channel_id}/posts?before={post_id}&per_page=30"))?;
        let after: PostsPage = self.get(
            &format!("/channels/{channel_id}/posts?after={post_id}&per_page=30"))?;
        let center: Post = self.get(&format!("/posts/{post_id}"))?;
        if center.channel_id != channel_id { bail!("Сообщение находится в другом канале"); }
        let mut posts = before.chronological();
        if center.is_channel_root() { posts.push(center); }
        posts.extend(after.chronological());
        posts.retain(Post::is_channel_root);
        posts.sort_by(|a, b| (a.create_at, &a.id).cmp(&(b.create_at, &b.id)));
        posts.dedup_by(|a, b| a.id == b.id);
        self.resolve_post_authors(&posts)?;
        Ok(posts)
    }

    pub fn thread(&mut self, root_id: &str) -> Result<Vec<Post>> {
        let page: PostsPage = self.get(&format!("/posts/{root_id}/thread?per_page=60"))?;
        let result = page.chronological();
        self.resolve_post_authors(&result)?;
        Ok(result)
    }

    fn resolve_post_authors(&mut self, posts: &[Post]) -> Result<()> {
        let unknown = posts.iter().filter(|p|
            !p.is_system() && !p.user_id.is_empty()
                && !self.user_cache.contains_key(&p.user_id))
            .map(|p| p.user_id.clone()).collect::<HashSet<_>>();
        self.resolve_users(unknown)
    }

    fn resolve_users(&mut self, unknown: HashSet<String>) -> Result<()> {
        let ids: Vec<String> = unknown.into_iter().collect();
        for batch in ids.chunks(100) {
            if batch.is_empty() { continue; }
            let users: Vec<User> = self.post_json("/users/ids", &batch)?;
            for user in users { self.user_cache.insert(user.id.clone(), user.label()); }
        }
        Ok(())
    }

    pub fn user_labels(&self) -> HashMap<String, String> { self.user_cache.clone() }

    /// Server-owned scheduling (Mattermost 10.3+, subject to server permissions/license).
    /// No client timer, stored auth credentials or background retry loop.
    pub fn create_scheduled_post(
        &self, channel_id: &str, message: &str, root_id: Option<&str>, scheduled_at: i64
    ) -> Result<()> {
        safe_file_id(channel_id)?;
        if let Some(root) = root_id { safe_file_id(root)?; }
        let message = message.trim();
        if message.is_empty() || message.len() > 16 * 1024 {
            bail!("Запланированное сообщение должно содержать от 1 до 16 КиБ");
        }
        let now = chrono::Utc::now().timestamp_millis();
        if scheduled_at < now + 60_000 || scheduled_at > now + 365_i64 * 86_400_000 {
            bail!("Выберите время минимум через минуту и не более чем через год");
        }
        let _: ScheduledPost = self.post_json("/posts/schedule", &json!({
            "channel_id": channel_id,
            "message": message,
            "root_id": root_id.unwrap_or(""),
            "scheduled_at": scheduled_at
        }))?;
        Ok(())
    }

    pub fn scheduled_posts(&self, team_id: &str) -> Result<Vec<ScheduledPost>> {
        safe_file_id(team_id)?;
        // The endpoint returns a map of channel -> posts without pagination.
        // Hard-cap response to 2 MiB before JSON deserialization to bound RAM.
        const MAX_BYTES: u64 = 2 * 1024 * 1024;
        let response = response_ok(self.client.get(self.url(&format!(
            "/posts/scheduled/team/{team_id}?includeDirectChannels=true"
        ))).bearer_auth(&self.token).send()
            .context("Не удалось получить отложенные сообщения")?)?;
        let mut bytes = Vec::new();
        response.take(MAX_BYTES + 1).read_to_end(&mut bytes)
            .context("Не удалось прочитать список отложенных сообщений")?;
        if bytes.len() as u64 > MAX_BYTES {
            bail!("Список отложенных сообщений слишком большой для Lite");
        }
        let grouped: HashMap<String, Vec<ScheduledPost>> =
            serde_json::from_slice(&bytes).context("Некорректный ответ со списком сообщений")?;
        let mut results: Vec<ScheduledPost> = grouped.into_values()
            .flatten().filter(|post| !post.id.is_empty() && post.scheduled_at > 0)
            .collect();
        results.sort_by_key(|post| (post.scheduled_at, post.id.clone()));
        results.truncate(80);
        Ok(results)
    }

    pub fn update_scheduled_post(&self, post: &ScheduledPost, message: &str, at: i64)
        -> Result<()> {
        if post.user_id != self.me.id {
            bail!("Нельзя изменить сообщение другого пользователя");
        }
        let payload = scheduled_edit_body(post, message, at)?;
        response_ok(self.client.put(self.url(&format!("/posts/schedule/{}", post.id)))
            .bearer_auth(&self.token)
            .json(&payload)
            .send().context("Не удалось изменить отложенное сообщение")?)?;
        Ok(())
    }

    pub fn delete_scheduled_post(&self, scheduled_id: &str) -> Result<()> {
        safe_file_id(scheduled_id)?;
        response_ok(self.client.delete(self.url(&format!("/posts/schedule/{scheduled_id}")))
            .bearer_auth(&self.token).send()
            .context("Не удалось отменить отложенное сообщение")?)?;
        Ok(())
    }

    /// Discover user-visible built-in and integration slash commands.
    /// Admin access is not required; the server decides what is permitted.
    pub fn autocomplete_slash_commands(&self, team_id: &str)
        -> Result<Vec<crate::slash_commands::SlashCommand>> {
        safe_file_id(team_id)?;
        let commands: Vec<crate::slash_commands::SlashCommand> =
            self.get(&format!("/teams/{team_id}/commands/autocomplete"))?;
        Ok(crate::slash_commands::bounded_commands(commands))
    }

    /// Invoke the official API instead of publishing "/..." as a plain post.
    /// The Mattermost server enforces the use_slash_commands permission and
    /// decides whether a command is built-in, plugin-backed or custom.
    pub fn execute_slash_command(&self, channel_id: &str, team_id: &str,
        command: &str, root_id: Option<&str>)
        -> Result<crate::slash_commands::SlashResponse> {
        safe_file_id(channel_id)?;
        if !team_id.is_empty() { safe_file_id(team_id)?; }
        if let Some(root) = root_id.filter(|value| !value.is_empty()) {
            safe_file_id(root)?;
        }
        if !crate::slash_commands::is_command(command) {
            bail!("Некорректный формат slash-команды");
        }
        self.post_json("/commands/execute", &json!({
            "channel_id": channel_id,
            "team_id": team_id,
            "root_id": root_id.unwrap_or(""),
            "command": command
        }))
    }

    /// Request a Mattermost-managed DM reminder for an existing post.
    /// The server enforces read_channel permission, plan and one-per-post policy.
    /// This never schedules work locally and does not access post content.
    pub fn set_post_reminder(&self, post_id: &str, target_time: i64)
        -> Result<()> {
        safe_file_id(post_id)?;
        safe_file_id(&self.me.id)?;
        crate::post_reminders::validate_target(
            chrono::Utc::now().timestamp_millis(), target_time)
            .map_err(anyhow::Error::msg)?;
        let _: serde_json::Value = self.post_json(
            &format!("/users/{}/posts/{post_id}/reminder", self.me.id),
            &json!({ "target_time": target_time })
        )?;
        Ok(())
    }

    /// Explicit forwarding with source snapshot and membership checks.
    /// Optional attachments are downloaded via authenticated API and re-uploaded
    /// as new file IDs, never re-parented by ID.
    pub fn forward_post_copy(&self, source_post_id: &str,
        source_channel_id: &str, target_channel_id: &str, comment: &str,
        confirmed: bool, selection: &crate::message_forward::ForwardSelection) -> Result<()> {
        if !confirmed { bail!("Не подтверждена передача сообщения получателям"); }
        safe_file_id(source_post_id)?;
        safe_file_id(source_channel_id)?;
        safe_file_id(target_channel_id)?;
        let post: Post = self.get(&format!("/posts/{source_post_id}"))?;
        let source: Channel = self.get(&format!("/channels/{source_channel_id}"))?;
        let target: Channel = self.get(&format!("/channels/{target_channel_id}"))?;
        if !crate::message_forward::forwardable_source(&post, &source) {
            bail!("Исходное сообщение недоступно для пересылки");
        }
        if !crate::message_forward::forwardable_target(&source, &target) {
            bail!("Недоступный или совпадающий с исходным канал назначения");
        }
        if post.id != source_post_id || source.id != source_channel_id || target.id != target_channel_id {
            bail!("Сервер вернул неожиданные идентификаторы");
        }
        self.channel_my_member(source_channel_id)?;
        self.channel_my_member(target_channel_id)?;
        selection.validate(&post).map_err(anyhow::Error::msg)?;
        let author = if safe_file_id(&post.user_id).is_ok() {
            self.get::<User>(&format!("/users/{}", post.user_id))
                .ok().map(|user| user.label())
        } else { None };
        let message = crate::message_forward::forwarded_copy_with_files(
            &post, comment, author.as_deref(), selection.include_files)
            .map_err(anyhow::Error::msg)?;
        let priority = ComposePriority::default();
        // Reject oversized quoted content before downloading or uploading bytes.
        let _ = post_priority::create_post_payload(target_channel_id, &message, None, &[], priority)?;
        if !selection.include_files {
            return self.send_post(target_channel_id, &message, None);
        }

        // Preflight every attachment before transferring any. The total is
        // bounded; only temporary anonymous files are used, not a local cache.
        let mut total = 0u64;
        let mut infos = Vec::new();
        for id in &selection.file_ids {
            let info = self.file_info(id)?;
            if info.id != *id { bail!("Некорректный ответ о вложении"); }
            crate::message_forward::safe_attachment_name(&info.name)
                .map_err(anyhow::Error::msg)?;
            total = crate::message_forward::checked_file_total(total, info.size)
                .map_err(anyhow::Error::msg)?;
            infos.push(info);
        }
        let mut form = reqwest::blocking::multipart::Form::new()
            .text("channel_id", target_channel_id.to_owned());
        for info in infos {
            let size = info.size as u64;
            let name = crate::message_forward::safe_attachment_name(&info.name)
                .map_err(anyhow::Error::msg)?.to_owned();
            let response = response_ok(self.client.get(self.url(&format!("/files/{}", info.id)))
                .bearer_auth(&self.token).timeout(Duration::from_secs(240))
                .send().context("Не удалось получить вложение для пересылки")?)?;
            if response.content_length().is_some_and(|len| len != size) {
                bail!("Размер вложения изменился. Открой пересылку заново.");
            }
            let mut tmp = tempfile::tempfile().context("Не удалось создать временный файл")?;
            let copied = std::io::copy(&mut response.take(size + 1), &mut tmp)
                .context("Не удалось прочитать вложение")?;
            if copied != size { bail!("Размер вложения не совпадает с метаданными"); }
            std::io::Seek::seek(&mut tmp, std::io::SeekFrom::Start(0))
                .context("Не удалось подготовить временное вложение")?;
            let part = reqwest::blocking::multipart::Part::reader_with_length(tmp, size)
                .file_name(name);
            form = form.part("files", part);
        }
        // Recheck the source after the potentially slow downloads.
        let current: Post = self.get(&format!("/posts/{source_post_id}"))?;
        if !crate::message_forward::forwardable_source(&current, &source) {
            bail!("Исходное сообщение больше недоступно");
        }
        selection.validate(&current).map_err(anyhow::Error::msg)?;
        self.channel_my_member(source_channel_id)?;
        self.channel_my_member(target_channel_id)?;
        let upload: UploadResponse = response_ok(self.client.post(self.url("/files"))
            .bearer_auth(&self.token).multipart(form)
            .timeout(Duration::from_secs(240))
            .send().context("Не удалось загрузить копии вложений")?)?
            .json().context("Некорректный ответ загрузки вложений")?;
        let ids: Vec<String> = upload.file_infos.into_iter().map(|file| file.id).collect();
        if !crate::message_forward::valid_uploaded_ids(&selection.file_ids, &ids) {
            bail!("Сервер вернул некорректные идентификаторы копий файлов");
        }
        let body = post_priority::create_post_payload(target_channel_id, &message, None, &ids, priority)?;
        // Do not retry automatically: a timed-out POST could already be committed.
        let _: Post = self.post_json("/posts", &body)
            .context("Не удалось подтвердить публикацию. Проверь канал назначения перед повтором.")?;
        Ok(())
    }

    /// Acknowledge or un-acknowledge a post using the authenticated user's
    /// ordinary permissions. Mattermost controls timing and eligible posts.
    pub fn set_post_acknowledgement(&self, post_id: &str,
        acknowledged: bool) -> Result<()> {
        safe_file_id(post_id)?;
        safe_file_id(&self.me.id)?;
        let url = self.url(&format!("/users/{}/posts/{post_id}/ack", self.me.id));
        let request = if acknowledged { self.client.post(url) }
            else { self.client.delete(url) };
        let _ = response_ok(request.bearer_auth(&self.token).send()
            .context("Не удалось связаться с Mattermost для подтверждения сообщения")?)?;
        Ok(())
    }

    pub fn send_post(&self, channel_id: &str, message: &str, root_id: Option<&str>) -> Result<()> {
        self.send_post_with_priority(channel_id, message, root_id, ComposePriority::default())
    }

    pub fn send_post_with_priority(&self, channel_id: &str, message: &str,
        root_id: Option<&str>, priority: ComposePriority) -> Result<()> {
        safe_file_id(channel_id)?;
        if let Some(root) = root_id { safe_file_id(root)?; }
        let body = post_priority::create_post_payload(
            channel_id, message, root_id, &[], priority)?;
        let _: Post = self.post_json("/posts", &body)?;
        Ok(())
    }


    pub fn list_custom_emojis(&self, page: usize) -> Result<Vec<CustomEmoji>> {
        if page > 100 { bail!("Превышен допустимый номер страницы эмодзи"); }
        let mut emojis: Vec<CustomEmoji> =
            self.get(&format!("/emoji?page={page}&per_page=72&sort=name"))?;
        emojis.truncate(72);
        Ok(emojis)
    }

    pub fn upload_custom_emoji(&self, name: &str, path: &Path) -> Result<CustomEmoji> {
        let name = emoji_name(name)?.to_ascii_lowercase();
        if !path.is_file() { bail!("Выберите файл изображения"); }
        let meta = std::fs::metadata(path).context("Не удалось прочитать файл")?;
        if meta.len() == 0 || meta.len() > 512 * 1024 {
            bail!("Размер изображения должен быть не более 512 КБ");
        }
        let allowed = path.extension().and_then(|s| s.to_str())
            .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif"));
        if !allowed { bail!("Поддерживаются только PNG, JPG и GIF"); }
        let form = reqwest::blocking::multipart::Form::new()
            .text("emoji", json!({"name":name, "creator_id":self.me.id}).to_string())
            .file("image", path).context("Не удалось прочитать изображение")?;
        let emoji: CustomEmoji = response_ok(self.client.post(self.url("/emoji"))
            .bearer_auth(&self.token).multipart(form)
            .timeout(Duration::from_secs(45))
            .send().context("Не удалось загрузить эмодзи")?)?
            .json().context("Сервер вернул неожиданный ответ на загрузку эмодзи")?;
        Ok(emoji)
    }

    pub fn delete_custom_emoji(&self, emoji_id: &str) -> Result<()> {
        safe_file_id(emoji_id)?;
        response_ok(self.client.delete(self.url(&format!("/emoji/{emoji_id}")))
            .bearer_auth(&self.token).send()
            .context("Не удалось удалить эмодзи")?)?;
        Ok(())
    }

    pub fn custom_emoji_image(&self, emoji_id: &str) -> Result<Vec<u8>> {
        safe_file_id(emoji_id)?;
        self.read_small_image(&format!("/emoji/{emoji_id}/image"))
    }

    pub fn search_emoji(&self, term: &str) -> Result<Vec<CustomEmoji>> {
        let term = term.trim().trim_matches(':');
        if term.chars().count() < 2 || term.chars().count() > 64 {
            return Ok(Vec::new());
        }
        if !term.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '+') {
            bail!("В поиске эмодзи допустимы только буквы, цифры и _ - +");
        }
        let mut results: Vec<CustomEmoji> = self.post_json("/emoji/search",
            &json!({"term": term, "prefix_only": false}))?;
        results.retain(|e| !e.name.is_empty() && e.name.len() <= 64);
        results.truncate(50);
        Ok(results)
    }

    pub fn search_users(&self, term: &str) -> Result<Vec<User>> {
        let term = term.trim();
        if term.chars().count() < 1 { return Ok(Vec::new()); }
        let mut matches: Vec<User> = self.post_json("/users/search", &json!({
            "term": term, "allow_inactive": false
        }))?;
        matches.retain(|user| user.id != self.me.id);
        matches.truncate(35);
        Ok(matches)
    }

    pub fn create_direct(&self, user_ids: &[String]) -> Result<Channel> {
        let mut participants = vec![self.me.id.clone()];
        participants.extend(user_ids.iter().filter(|id| *id != &self.me.id).cloned());
        participants.sort();
        participants.dedup();
        if participants.len() < 2 || participants.len() > 8 {
            bail!("Выбери от одного до семи собеседников");
        }
        let route = if participants.len() == 2 { "/channels/direct" } else { "/channels/group" };
        self.post_json(route, &participants)
    }

    pub fn preferences(&self, category: &str) -> Result<Vec<Preference>> {
        if !matches!(category, "favorite_channel" | "flagged_post") {
            bail!("Неподдерживаемый тип настроек");
        }
        self.get(&format!("/users/{}/preferences/{category}", self.me.id))
    }

    pub fn set_preference(&self, category: &str, name: &str, enabled: bool) -> Result<()> {
        if !matches!(category, "favorite_channel" | "flagged_post") {
            bail!("Неподдерживаемая настройка");
        }
        safe_file_id(name)?;
        let pref = json!([{
            "user_id": self.me.id,
            "category": category,
            "name": name,
            "value": "true"
        }]);
        let route = if enabled {
            format!("/users/{}/preferences", self.me.id)
        } else {
            format!("/users/{}/preferences/delete", self.me.id)
        };
        let request = if enabled {
            self.client.put(self.url(&route))
        } else {
            self.client.post(self.url(&route))
        };
        response_ok(request.bearer_auth(&self.token).json(&pref)
            .send().context("Ошибка сохранения пользовательских настроек")?)?;
        Ok(())
    }

    pub fn flagged_posts(&mut self) -> Result<Vec<Post>> {
        let list: PostsPage = self.get(
            &format!("/users/{}/posts/flagged?page=0&per_page=60", self.me.id)
        )?;
        let posts = list.chronological();
        self.resolve_post_authors(&posts)?;
        Ok(posts)
    }

    pub fn pin_post(&self, post_id: &str, pin: bool) -> Result<()> {
        safe_file_id(post_id)?;
        let op = if pin { "pin" } else { "unpin" };
        response_ok(self.client.post(self.url(&format!("/posts/{post_id}/{op}")))
            .bearer_auth(&self.token).send().context("Не удалось изменить закрепление")?)?;
        Ok(())
    }

    /// Returns true for an added reaction and false for a removed reaction.
    pub fn toggle_reaction(&self, post_id: &str, cached: Option<&Post>, emoji: &str) -> Result<bool> {
        safe_file_id(post_id)?;
        let emoji = emoji_name(emoji)?;
        let fetched: Post;
        let post = match cached {
            Some(post) => post,
            None => {
                fetched = self.get(&format!("/posts/{post_id}"))?;
                &fetched
            }
        };
        let mine = post.metadata.reactions.iter()
            .any(|r| r.user_id == self.me.id && r.emoji_name == emoji);
        if mine {
            response_ok(self.client.delete(self.url(&format!(
                "/users/{}/posts/{post_id}/reactions/{emoji}", self.me.id)))
                .bearer_auth(&self.token).send().context("Не удалось снять реакцию")?)?;
        } else {
            self.react(post_id, emoji)?;
        }
        Ok(!mine)
    }

    pub fn channel_directory(&self, team_id: &str, search: &str) -> Result<Vec<Channel>> {
        safe_file_id(team_id)?;
        let mut channels: Vec<Channel> = if search.trim().is_empty() {
            self.get(&format!("/teams/{team_id}/channels?page=0&per_page=60"))?
        } else {
            self.post_json(&format!("/teams/{team_id}/channels/search"),
                &json!({"term": search.trim()}))?
        };
        channels.truncate(80);
        channels.sort_by_key(|c| c.display_name.to_lowercase());
        Ok(channels)
    }

    pub fn create_channel(&self, team_id: &str, name: &str,
        display_name: &str, is_private: bool) -> Result<Channel> {
        safe_file_id(team_id)?;
        let name = name.trim().to_lowercase();
        let display_name = display_name.trim();
        if name.len() < 2 || name.len() > 64 ||
            !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') ||
            name.starts_with('-') || name.ends_with('-') {
            bail!("Укажите корректное имя канала: латиница, цифры и дефисы");
        }
        if display_name.is_empty() || display_name.chars().count() > 64 {
            bail!("Отображаемое имя должно содержать до 64 символов");
        }
        self.post_json("/channels", &json!({
            "team_id": team_id,
            "name": name,
            "display_name": display_name,
            "type": if is_private { "P" } else { "O" }
        }))
    }

    pub fn invite_to_channel(&self, channel_id: &str, user_id: &str) -> Result<()> {
        safe_file_id(channel_id)?;
        safe_file_id(user_id)?;
        let _: ChannelMember = self.post_json(&format!("/channels/{channel_id}/members"),
            &json!({"user_id": user_id}))?;
        Ok(())
    }

    pub fn join_channel(&self, channel_id: &str) -> Result<()> {
        safe_file_id(channel_id)?;
        let _: ChannelMember = self.post_json(
            &format!("/channels/{channel_id}/members"), &json!({"user_id": self.me.id}))?;
        Ok(())
    }

    pub fn leave_channel(&self, channel_id: &str) -> Result<()> {
        safe_file_id(channel_id)?;
        response_ok(self.client.delete(self.url(
            &format!("/channels/{channel_id}/members/{}", self.me.id)))
            .bearer_auth(&self.token).send()
            .context("Не удалось покинуть канал")?)?;
        Ok(())
    }

    pub fn patch_channel(&self, channel_id: &str, title: &str,
        purpose: &str, header: &str, channel_kind: &str) -> Result<Channel> {
        safe_file_id(channel_id)?;
        let body = if channel_kind == "D" || channel_kind == "G" {
            json!({"header": header})
        } else {
            if title.trim().is_empty() || title.chars().count() > 64 {
                bail!("Отображаемое имя канала должно содержать до 64 символов");
            }
            json!({"display_name": title.trim(), "purpose": purpose, "header": header})
        };
        response_ok(self.client.put(self.url(&format!("/channels/{channel_id}/patch")))
            .bearer_auth(&self.token).json(&body)
            .send().context("Не удалось изменить канал")?)?
            .json().context("Сервер вернул неожиданный ответ для настроек канала")
    }

    pub fn channel_my_member(&self, channel_id: &str) -> Result<ChannelMember> {
        safe_file_id(channel_id)?;
        self.get(&format!("/channels/{channel_id}/members/{}", self.me.id))
    }

    /// Only the current user's per-channel notification properties. Preserve
    /// existing channel prefs rather than overwriting unknown keys.
    pub fn set_channel_notifications(&self, channel_id: &str,
        desktop: &str, email: &str, push: &str, ignore_mentions: &str)
        -> Result<HashMap<String, String>> {
        safe_file_id(channel_id)?;
        let current = self.channel_my_member(channel_id)?;
        let props = merged_channel_notify_props(&current.notify_props,
            desktop, email, push, ignore_mentions)?;
        response_ok(self.client.put(self.url(
            &format!("/channels/{channel_id}/members/{}/notify_props", self.me.id)))
            .bearer_auth(&self.token).json(&props)
            .send().context("Не удалось изменить уведомления канала")?)?;
        Ok(self.channel_my_member(channel_id)?.notify_props)
    }

    pub fn channel_users(&self, channel_id: &str) -> Result<Vec<User>> {
        safe_file_id(channel_id)?;
        let mut members: Vec<ChannelMember> = self.get(
            &format!("/channels/{channel_id}/members?page=0&per_page=100"))?;
        members.truncate(100);
        let ids: Vec<String> = members.into_iter().map(|m| m.user_id)
            .filter(|s| !s.is_empty()).collect();
        if ids.is_empty() { return Ok(Vec::new()); }
        let mut users: Vec<User> = self.post_json("/users/ids", &ids)?;
        users.sort_by_key(|u| u.label().to_lowercase());
        Ok(users)
    }

    /// All account settings use ONLY the authenticated user's identity,
    /// never an administrator token, and never change server configuration.
    pub fn my_profile(&self) -> Result<User> {
        self.get("/users/me")
    }

    /// Save user notification preferences via PATCH /users/me/patch. Read the
    /// current map immediately before writing: the official desktop/mobile
    /// apps store additional notify_props keys we must not erase.
    pub fn set_my_notifications(&self, desktop: &str, email: &str, push: &str)
        -> Result<User> {
        let current = self.my_profile()?;
        let notify_props = merged_notify_props(&current.notify_props, desktop, email, push)?;
        let result: User = response_ok(self.client.put(self.url(
            &format!("/users/{}/patch", self.me.id)))
            .bearer_auth(&self.token)
            .json(&json!({"notify_props": notify_props}))
            .send().context("Не удалось сохранить настройки уведомлений")?)?
            .json().context("Сервер вернул неверный профиль после изменения уведомлений")?;
        // A policy-managed server can silently ignore some requested fields.
        // Fetch the authoritative values before reporting success.
        if result.id != self.me.id {
            bail!("Сервер вернул неожиданный профиль пользователя");
        }
        self.my_profile()
    }

    /// Only ordinary self-service profile fields are exposed. The server
    /// retains control of username, email, roles, passwords and SSO.
    pub fn patch_my_profile(&self, nickname: &str, position: &str) -> Result<User> {
        let nickname = nickname.trim();
        let position = position.trim();
        if nickname.chars().count() > 64 || position.chars().count() > 128 {
            bail!("Слишком длинное отображаемое имя или должность");
        }
        if [nickname, position].iter().any(|value|
            value.chars().any(|c| c.is_control() || c == '<' || c == '>')) {
            bail!("Имя и должность содержат недопустимые символы");
        }
        let result: User = response_ok(self.client.put(self.url(
            &format!("/users/{}/patch", self.me.id)))
            .bearer_auth(&self.token)
            .json(&json!({"nickname": nickname, "position": position}))
            .send().context("Сервер отклонил изменение профиля")?)?
            .json().context("Сервер вернул некорректный профиль")?;
        if result.id != self.me.id {
            bail!("Сервер вернул неожиданный профиль пользователя");
        }
        self.my_profile()
    }

    pub fn user_profile(&self, user_id: &str) -> Result<User> {
        safe_file_id(user_id)?;
        self.get(&format!("/users/{user_id}"))
    }

    /// Resolve only the participants of an explicitly opened post viewer.
    /// This never enumerates users outside the provided bounded IDs.
    pub fn post_people_profiles(&self, ids: &[String]) -> Result<Vec<User>> {
        if ids.is_empty() { return Ok(Vec::new()); }
        if ids.len() > crate::post_people::MAX_PEOPLE_LOOKUP {
            bail!("Превышен предел списка участников сообщения");
        }
        let mut unique = Vec::new();
        let mut seen = HashSet::new();
        for id in ids {
            safe_file_id(id)?;
            if seen.insert(id.as_str()) { unique.push(id.as_str()); }
        }
        let mut result: Vec<User> = self.post_json("/users/ids", &unique)?;
        result.retain(|user| seen.contains(user.id.as_str()));
        result.truncate(crate::post_people::MAX_PEOPLE_LOOKUP);
        Ok(result)
    }

    /// Batch only IDs of currently listed direct-message participants, not
    /// the entire organization; keep server usage and client RAM bounded.
    pub fn user_statuses(&self, user_ids: &[String]) -> Result<Vec<UserStatus>> {
        let ids: Vec<&str> = user_ids.iter().filter(|id| safe_file_id(id).is_ok())
            .take(48).map(String::as_str).collect();
        if ids.is_empty() { return Ok(Vec::new()); }
        self.post_json("/users/status/ids", &ids)
    }

    /// Standard Mattermost typing endpoint. This sends a presence signal only;
    /// no draft body, text fragment or attachment is transmitted.
    pub fn publish_typing(&self, channel_id: &str, root_id: &str) -> Result<()> {
        safe_file_id(channel_id)?;
        if !root_id.is_empty() { safe_file_id(root_id)?; }
        response_ok(self.client.post(self.url("/users/me/typing"))
            .bearer_auth(&self.token)
            .json(&json!({"channel_id": channel_id, "parent_id": root_id}))
            .timeout(Duration::from_secs(3))
            .send().context("Не удалось отправить индикатор ввода")?)?;
        Ok(())
    }

    pub fn user_status(&self, user_id: &str) -> Result<UserStatus> {
        safe_file_id(user_id)?;
        self.get(&format!("/users/{user_id}/status"))
    }

    pub fn update_my_status(&self, status: &str) -> Result<()> {
        if !matches!(status, "online" | "away" | "dnd" | "offline") {
            bail!("Неизвестный статус");
        }
        response_ok(self.client.put(self.url(
            &format!("/users/{}/status", self.me.id)))
            .bearer_auth(&self.token)
            .json(&json!({"user_id": self.me.id, "status": status}))
            .send().context("Не удалось установить статус")?)?;
        Ok(())
    }

    pub fn channel_bookmarks(&self, channel_id: &str) -> Result<Vec<ChannelBookmark>> {
        safe_file_id(channel_id)?;
        let mut list: Vec<ChannelBookmark> =
            self.get(&format!("/channels/{channel_id}/bookmarks"))?;
        list.retain(|bookmark| bookmark.delete_at == 0);
        list.sort_by_key(|bookmark| (bookmark.sort_order, bookmark.id.clone()));
        list.truncate(50);
        Ok(list)
    }

    pub fn create_link_bookmark(&self, channel_id: &str,
        name: &str, link: &str) -> Result<()> {
        safe_file_id(channel_id)?;
        validate_bookmark(name, link)?;
        let _: ChannelBookmark = self.post_json(
            &format!("/channels/{channel_id}/bookmarks"),
            &json!({"display_name": name.trim(), "type": "link", "link_url": link.trim()})
        )?;
        Ok(())
    }

    pub fn patch_link_bookmark(&self, channel_id: &str,
        bookmark_id: &str, name: &str, link: &str) -> Result<()> {
        safe_file_id(channel_id)?;
        safe_file_id(bookmark_id)?;
        validate_bookmark(name, link)?;
        response_ok(self.client.patch(self.url(&format!(
            "/channels/{channel_id}/bookmarks/{bookmark_id}"
        ))).bearer_auth(&self.token)
            .json(&json!({"display_name": name.trim(), "link_url": link.trim()}))
            .send().context("Не удалось изменить закладку")?)?;
        Ok(())
    }

    pub fn reorder_channel_bookmark(&self, channel_id: &str,
        bookmark_id: &str, order: i64) -> Result<()> {
        safe_file_id(channel_id)?;
        safe_file_id(bookmark_id)?;
        if !(0..50).contains(&order) {
            bail!("Недопустимый порядок закладки");
        }
        response_ok(self.client.post(self.url(&format!(
            "/channels/{channel_id}/bookmarks/{bookmark_id}/sort_order"
        ))).bearer_auth(&self.token)
            .json(&order)
            .send().context("Не удалось переместить закладку")?)?;
        Ok(())
    }

    pub fn remove_channel_bookmark(&self, channel_id: &str,
        bookmark_id: &str) -> Result<()> {
        safe_file_id(channel_id)?;
        safe_file_id(bookmark_id)?;
        response_ok(self.client.delete(self.url(&format!(
            "/channels/{channel_id}/bookmarks/{bookmark_id}"
        ))).bearer_auth(&self.token)
            .send().context("Не удалось удалить закладку")?)?;
        Ok(())
    }

    pub fn channel_pinned(&mut self, channel_id: &str) -> Result<Vec<Post>> {
        safe_file_id(channel_id)?;
        let page: PostsPage = self.get(&format!("/channels/{channel_id}/pinned"))?;
        let posts = page.chronological();
        self.resolve_post_authors(&posts)?;
        Ok(posts)
    }

    pub fn followed_threads(&self, team_id: &str, page: usize) -> Result<FollowedThreadsPage> {
        safe_file_id(team_id)?;
        validate_followed_page(page)?;
        let mut result: FollowedThreadsPage = self.get(&format!(
            "/users/{}/teams/{team_id}/threads?page={page}&per_page={FOLLOWED_THREADS_PAGE_SIZE}&extended=false",
            self.me.id
        ))?;
        result.threads.truncate(FOLLOWED_THREADS_PAGE_SIZE);
        Ok(result)
    }

    pub fn mark_post_unread(&self, post_id: &str) -> Result<()> {
        safe_file_id(post_id)?;
        response_ok(self.client.post(self.url(&format!(
            "/users/{}/posts/{post_id}/set_unread", self.me.id
        ))).bearer_auth(&self.token).send()
            .context("Не удалось пометить сообщение непрочитанным")?)?;
        Ok(())
    }

    pub fn mark_thread_unread(&self, team_id: &str, root_id: &str, post_id: &str) -> Result<()> {
        safe_file_id(team_id)?;
        safe_file_id(root_id)?;
        safe_file_id(post_id)?;
        response_ok(self.client.post(self.url(&format!(
            "/users/{}/teams/{team_id}/threads/{root_id}/set_unread/{post_id}", self.me.id
        ))).bearer_auth(&self.token).send()
            .context("Не удалось пометить обсуждение непрочитанным")?)?;
        Ok(())
    }

    pub fn set_thread_following(&self, team_id: &str, root_id: &str, follow: bool) -> Result<()> {
        safe_file_id(team_id)?;
        safe_file_id(root_id)?;
        let route = self.url(&format!(
            "/users/{}/teams/{team_id}/threads/{root_id}/following", self.me.id
        ));
        let req = if follow { self.client.put(route) } else { self.client.delete(route) };
        response_ok(req.bearer_auth(&self.token).send()
            .context("Не удалось изменить отслеживание обсуждения")?)?;
        Ok(())
    }

    pub fn set_custom_status(&self, text: &str, emoji: &str, duration: &str) -> Result<()> {
        let text = text.trim();
        let emoji = emoji.trim().trim_matches(':');
        if text.is_empty() || text.chars().count() > 100 {
            bail!("Статус должен содержать от 1 до 100 символов");
        }
        if emoji.is_empty() || emoji.len() > 64 ||
            !emoji.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'+') {
            bail!("Укажите стандартное имя эмодзи, например speech_balloon");
        }
        if !matches!(duration, "thirty_minutes" | "one_hour" | "four_hours" | "today" | "this_week") {
            bail!("Неподдерживаемый срок действия статуса");
        }
        response_ok(self.client.put(self.url(&format!(
            "/users/{}/status/custom", self.me.id
        ))).bearer_auth(&self.token).json(&json!({
            "emoji": emoji, "text": text, "duration": duration
        })).send().context("Не удалось обновить пользовательский статус")?)?;
        Ok(())
    }

    pub fn clear_custom_status(&self) -> Result<()> {
        response_ok(self.client.delete(self.url(&format!(
            "/users/{}/status/custom", self.me.id
        ))).bearer_auth(&self.token).send()
            .context("Не удалось удалить пользовательский статус")?)?;
        Ok(())
    }

    pub fn remove_channel_member(&self, channel_id: &str, user_id: &str) -> Result<()> {
        safe_file_id(channel_id)?;
        safe_file_id(user_id)?;
        if user_id == self.me.id {
            bail!("Используй команду выхода из канала для своей учётной записи");
        }
        response_ok(self.client.delete(self.url(&format!(
            "/channels/{channel_id}/members/{user_id}"
        ))).bearer_auth(&self.token).send()
            .context("Не удалось удалить участника канала")?)?;
        Ok(())
    }

    pub fn sidebar_categories(&self, team_id: &str) -> Result<Vec<SidebarCategory>> {
        safe_file_id(team_id)?;
        let categories: OrderedSidebarCategories = self.get(&format!(
            "/users/{}/teams/{team_id}/channels/categories", self.me.id))?;
        Ok(categories.in_display_order())
    }

    /// Persist a category's expand/collapse setting for this user and team.
    /// Keep every existing channel assignment intact in the PUT body.
    pub fn set_sidebar_collapsed(&self, team_id: &str,
        category_id: &str, collapsed: bool) -> Result<()> {
        safe_file_id(team_id)?;
        safe_file_id(category_id)?;
        let route = format!(
            "/users/{}/teams/{team_id}/channels/categories/{category_id}", self.me.id
        );
        // Fetch immediately before PUT: another Mattermost client may have
        // changed channel assignments since we loaded the sidebar.
        let current: SidebarCategory = self.get(&route)?;
        let body = sidebar_collapse_body(&self.me.id, team_id, &current, collapsed)?;
        response_ok(self.client.put(self.url(&route)).bearer_auth(&self.token)
            .json(&body).send().context("Не удалось сохранить состояние категории")?)?;
        Ok(())
    }

    pub fn move_sidebar_channel(&self, team_id: &str,
        channel_id: &str, target_category_id: &str) -> Result<()> {
        safe_file_id(team_id)?;
        safe_file_id(channel_id)?;
        safe_file_id(target_category_id)?;
        let route = format!(
            "/users/{}/teams/{team_id}/channels/categories", self.me.id
        );
        // Use current server state and one bulk PUT; never mutate categories
        // locally before the server has accepted the channel move.
        let current: serde_json::Value = self.get(&route)?;
        let payload = sidebar_move_body(&current, channel_id, target_category_id)?;
        response_ok(self.client.put(self.url(&route)).bearer_auth(&self.token)
            .json(&payload).send().context("Не удалось переместить канал")?)?;
        Ok(())
    }

    pub fn reorder_sidebar_channel(&self, team_id: &str, category_id: &str,
        channel_id: &str, direction: i8) -> Result<()> {
        safe_file_id(team_id)?;
        safe_file_id(category_id)?;
        safe_file_id(channel_id)?;
        let route = format!("/users/{}/teams/{team_id}/channels/categories", self.me.id);
        let current: serde_json::Value = self.get(&route)?;
        let payload = sidebar_reorder_channel_body(&current, category_id, channel_id, direction)?;
        response_ok(self.client.put(self.url(&route)).bearer_auth(&self.token)
            .json(&payload).send().context("Не удалось сохранить порядок каналов")?)?;
        Ok(())
    }

    pub fn cross_drop_sidebar_channel(&self, team_id: &str, source_category: &str,
        target_category: &str, channel_id: &str, anchor_id: Option<&str>,
        before: bool) -> Result<()> {
        safe_file_id(team_id)?;
        let route = format!("/users/{}/teams/{team_id}/channels/categories", self.me.id);
        let current: serde_json::Value = self.get(&route)?;
        let body = sidebar_cross_drop_body(&current,
            source_category, target_category, channel_id, anchor_id, before)?;
        response_ok(self.client.put(self.url(&route)).bearer_auth(&self.token)
            .json(&body).send().context("Не удалось перенести канал между категориями")?)?;
        Ok(())
    }

    pub fn drop_sidebar_channel(&self, team_id: &str, category_id: &str,
        source_id: &str, target_id: &str, before: bool) -> Result<()> {
        safe_file_id(team_id)?;
        let route = format!("/users/{}/teams/{team_id}/channels/categories", self.me.id);
        let current: serde_json::Value = self.get(&route)?;
        let body = sidebar_drop_channel_body(&current,
            category_id, source_id, target_id, before)?;
        response_ok(self.client.put(self.url(&route)).bearer_auth(&self.token)
            .json(&body).send().context("Не удалось сохранить перетаскивание канала")?)?;
        Ok(())
    }

    pub fn set_sidebar_sorting(&self, team_id: &str, category_id: &str,
        sorting: &str) -> Result<()> {
        safe_file_id(team_id)?;
        safe_file_id(category_id)?;
        let route = format!("/users/{}/teams/{team_id}/channels/categories", self.me.id);
        let current: serde_json::Value = self.get(&route)?;
        let payload = sidebar_sort_body(&current, category_id, sorting)?;
        response_ok(self.client.put(self.url(&route)).bearer_auth(&self.token)
            .json(&payload).send().context("Не удалось сохранить сортировку категории")?)?;
        Ok(())
    }

    pub fn reorder_sidebar_category(&self, team_id: &str,
        category_id: &str, direction: i8) -> Result<()> {
        safe_file_id(team_id)?;
        safe_file_id(category_id)?;
        let base = format!("/users/{}/teams/{team_id}/channels/categories", self.me.id);
        // Read server-current categories/order immediately before writing.
        let current: OrderedSidebarCategories = self.get(&base)?;
        let order = sidebar_reordered_ids(&current, category_id, direction)?;
        response_ok(self.client.put(self.url(&format!("{base}/order")))
            .bearer_auth(&self.token).json(&order).send()
            .context("Не удалось изменить порядок категорий")?)?;
        Ok(())
    }

    pub fn create_sidebar_category(&self, team_id: &str, title: &str) -> Result<()> {
        safe_file_id(team_id)?;
        let title = valid_category_title(title)?;
        let route = format!("/users/{}/teams/{team_id}/channels/categories", self.me.id);
        let _: SidebarCategory = self.post_json(&route, &json!({
            "user_id": self.me.id,
            "team_id": team_id,
            "display_name": title,
            "type": "custom",
            "channel_ids": [],
            "collapsed": false
        }))?;
        Ok(())
    }

    pub fn rename_sidebar_category(&self, team_id: &str,
        category_id: &str, title: &str) -> Result<()> {
        safe_file_id(team_id)?;
        safe_file_id(category_id)?;
        let route = format!(
            "/users/{}/teams/{team_id}/channels/categories/{category_id}", self.me.id
        );
        // Re-fetch before the write to preserve channel moves made by
        // another session after this sidebar was first rendered.
        let current: SidebarCategory = self.get(&route)?;
        let body = renamed_sidebar_body(&self.me.id, team_id, &current, title)?;
        response_ok(self.client.put(self.url(&route)).bearer_auth(&self.token)
            .json(&body).send().context("Не удалось переименовать категорию")?)?;
        Ok(())
    }

    pub fn delete_sidebar_category(&self, team_id: &str, category_id: &str) -> Result<()> {
        safe_file_id(team_id)?;
        safe_file_id(category_id)?;
        let route = format!(
            "/users/{}/teams/{team_id}/channels/categories/{category_id}", self.me.id
        );
        let current: SidebarCategory = self.get(&route)?;
        if current.kind != "custom" {
            bail!("Системные и управляемые категории удалять нельзя");
        }
        response_ok(self.client.delete(self.url(&route)).bearer_auth(&self.token)
            .send().context("Не удалось удалить категорию")?)?;
        Ok(())
    }

    pub fn teams(&self) -> Result<Vec<Team>> {
        self.get("/users/me/teams")
    }

    pub fn memberships(&self) -> Result<Vec<ChannelMember>> {
        self.get("/users/me/channel_members")
    }

    pub fn search_posts(&mut self, terms: &str) -> Result<Vec<Post>> {
        let terms = terms.trim();
        if terms.is_empty() { return Ok(vec![]); }
        let page: PostsPage = self.post_json("/posts/search", &json!({
            "terms": terms,
            "is_or_search": false
        }))?;
        let posts = page.chronological();
        self.resolve_post_authors(&posts)?;
        Ok(posts)
    }

    /// Mattermost >=5.34 per team, >=10.2 across the user's teams.
    /// The official server handler decodes JSON SearchParameter.
    pub fn search_files(&self, team_id: Option<&str>, terms: &str)
        -> Result<Vec<crate::model::FileSearchHit>> {
        let terms = terms.trim();
        if terms.is_empty() { bail!("Пустой запрос поиска файлов"); }
        let path = if let Some(id) = team_id {
            safe_file_id(id)?;
            format!("/teams/{id}/files/search")
        } else { "/files/search".to_owned() };
        let response = self.client.post(self.url(&path)).bearer_auth(&self.token)
            .json(&json!({"terms": terms, "is_or_search": false,
                "page": 0, "per_page": crate::model::FILE_SEARCH_LIMIT,
                "include_deleted_channels": false}))
            .send().context("Нет соединения с Mattermost")?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            if team_id.is_none() {
                bail!("Поиск файлов по всем командам недоступен. Требуется Mattermost 10.2+; попробуй выбрать команду.");
            }
            bail!("Поиск файлов в команде недоступен. Требуется Mattermost 5.34+ и поддержка поиска на сервере.");
        }
        const MAX_RESPONSE_BYTES: u64 = 8 * 1024 * 1024;
        let response = response_ok(response)?;
        if response.content_length().is_some_and(|size| size > MAX_RESPONSE_BYTES) {
            bail!("Ответ поиска файлов слишком большой; уточни запрос");
        }
        let mut bytes = Vec::new();
        response.take(MAX_RESPONSE_BYTES + 1).read_to_end(&mut bytes)
            .context("Не удалось прочитать результаты поиска файлов")?;
        if bytes.len() as u64 > MAX_RESPONSE_BYTES {
            bail!("Ответ поиска файлов слишком большой; уточни запрос");
        }
        let page: crate::model::FileSearchPage = serde_json::from_slice(&bytes)
            .context("Некорректный ответ поиска файлов")?;
        Ok(page.into_hits())
    }

    /// Re-read the actual post with the user's token, never trust channel or
    /// thread identifiers inferred from cached file search metadata.
    pub fn file_source_post(&self, file_id: &str, post_id: &str) -> Result<Post> {
        safe_file_id(file_id)?;
        safe_file_id(post_id)?;
        let post: Post = self.get(&format!("/posts/{post_id}"))?;
        if post.id != post_id || post.delete_at != 0
            || !post.file_ids.iter().any(|id| id == file_id) {
            bail!("Файл больше не связан с доступным сообщением");
        }
        safe_file_id(&post.channel_id)?;
        if !post.root_id.is_empty() { safe_file_id(&post.root_id)?; }
        Ok(post)
    }

    pub fn mark_viewed(&self, channel_id: &str, previous: &str) -> Result<()> {
        let body = json!({"channel_id": channel_id, "prev_channel_id": previous});
        response_ok(self.client.post(self.url("/channels/members/me/view"))
            .bearer_auth(&self.token).json(&body).send()
            .context("Не удалось отметить канал прочитанным")?)?;
        Ok(())
    }

    pub fn edit_post(&self, post_id: &str, message: &str) -> Result<()> {
        let _: Post = response_ok(self.client.put(self.url(&format!("/posts/{post_id}/patch")))
            .bearer_auth(&self.token)
            .json(&json!({"message": message}))
            .send().context("Не удалось изменить сообщение")?)?
            .json().context("Сервер вернул неожиданный JSON")?;
        Ok(())
    }

    pub fn delete_post(&self, post_id: &str) -> Result<()> {
        response_ok(self.client.delete(self.url(&format!("/posts/{post_id}")))
            .bearer_auth(&self.token)
            .send().context("Не удалось удалить сообщение")?)?;
        Ok(())
    }

    pub fn react(&self, post_id: &str, emoji: &str) -> Result<()> {
        safe_file_id(post_id)?;
        let emoji = emoji_name(emoji)?;
        response_ok(self.client.post(self.url("/reactions"))
            .bearer_auth(&self.token)
            .json(&json!({"post_id": post_id, "user_id": self.me.id, "emoji_name": emoji}))
            .send().context("Не удалось поставить реакцию")?)?;
        Ok(())
    }


    pub fn upload_file(&self, channel_id: &str, source: &Path, root_id: Option<&str>) -> Result<()> {
        self.send_post_with_files(channel_id, "", root_id, &[source.to_path_buf()])
    }

    /// Upload files together and create ONE post; never cache entire files.
    /// Existing single-file API consumers use this non-interactive wrapper.
    pub fn send_post_with_files(&self, channel_id: &str, message: &str,
        root_id: Option<&str>, paths: &[PathBuf]) -> Result<()> {
        self.send_post_with_files_reported(channel_id, message, root_id, paths,
            Arc::new(AtomicBool::new(false)),
            Arc::new(|_, _| {}), &|| {})
    }

    /// Reports bytes consumed by reqwest, not bytes acknowledged by Mattermost.
    /// A cancel before /posts guarantees the draft is never published.
    /// After publishing begins, cancellation is intentionally disabled in the UI:
    /// a network timeout must not be reported as a successful cancellation.
    pub fn send_post_with_files_reported(&self, channel_id: &str, message: &str,
        root_id: Option<&str>, paths: &[PathBuf], cancelled: Arc<AtomicBool>,
        progress: ProgressSink, on_publishing: &dyn Fn()) -> Result<()> {
        self.send_post_with_files_priority_reported(channel_id, message, root_id,
            paths, ComposePriority::default(), cancelled, progress, on_publishing)
    }

    pub fn send_post_with_files_priority_reported(&self, channel_id: &str, message: &str,
        root_id: Option<&str>, paths: &[PathBuf], priority: ComposePriority,
        cancelled: Arc<AtomicBool>, progress: ProgressSink,
        on_publishing: &dyn Fn()) -> Result<()> {
        safe_file_id(channel_id)?;
        if let Some(root) = root_id { safe_file_id(root)?; }
        // Validate priority and root-post restrictions before uploading any files.
        let _ = post_priority::create_post_payload(
            channel_id, message, root_id, &[], priority)?;
        if cancelled.load(Ordering::Acquire) { bail!("Загрузка отменена"); }
        if paths.is_empty() {
            on_publishing();
            return self.send_post_with_priority(channel_id, message, root_id, priority);
        }
        validate_attachment_paths(paths)?;
        let total = paths.iter().try_fold(0u64, |sum, path| -> Result<u64> {
            Ok(sum.saturating_add(std::fs::metadata(path)?.len()))
        })?;
        let current = Arc::new(AtomicU64::new(0));
        (progress)(0, total);
        let mut form = reqwest::blocking::multipart::Form::new()
            .text("channel_id", channel_id.to_owned());
        for path in paths {
            if cancelled.load(Ordering::Acquire) { bail!("Загрузка отменена"); }
            let size = std::fs::metadata(path)
                .context("Не удалось прочитать размер вложения")?.len();
            let name = path.file_name().and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .ok_or_else(|| anyhow!("Неверное имя файла вложения"))?;
            // Multipart Part streams File in small chunks. Its explicit length
            // avoids buffering and ensures the server sees the right part size.
            let reader = upload_stream::open_file(path, Arc::clone(&cancelled),
                Arc::clone(&current), total, Arc::clone(&progress))
                .context("Не удалось открыть вложение")?;
            let part = reqwest::blocking::multipart::Part::reader_with_length(reader, size)
                .file_name(name.to_owned());
            form = form.part("files", part);
        }
        let response = self.client.post(self.url("/files"))
            .bearer_auth(&self.token).multipart(form)
            .timeout(Duration::from_secs(240))
            .send();
        if cancelled.load(Ordering::Acquire) { bail!("Загрузка отменена"); }
        let upload: UploadResponse = response_ok(response.context(
            "Ошибка загрузки вложений")?)?
            .json().context("Некорректный ответ сервера при загрузке")?;
        let ids: Vec<String> = upload.file_infos.into_iter().map(|f| f.id).collect();
        if ids.len() != paths.len() || ids.iter().any(|id| safe_file_id(id).is_err()) {
            bail!("Сервер вернул неверное количество идентификаторов файлов");
        }
        if cancelled.load(Ordering::Acquire) { bail!("Загрузка отменена"); }
        on_publishing();
        let body = post_priority::create_post_payload(
            channel_id, message, root_id, &ids, priority)?;
        let _: Post = self.post_json("/posts", &body)?;
        Ok(())
    }

    pub fn file_info(&self, file_id: &str) -> Result<FileInfo> {
        safe_file_id(file_id)?;
        self.get(&format!("/files/{file_id}/info"))
    }

    pub fn file_name(&self, file_id: &str) -> Result<String> {
        safe_file_id(file_id)?;
        let info: FileDetails = self.get(&format!("/files/{file_id}/info"))?;
        Ok(info.name)
    }

    pub fn download_file(&self, file_id: &str, destination: &Path) -> Result<()> {
        safe_file_id(file_id)?;
        let mut response = response_ok(self.client.get(self.url(&format!("/files/{file_id}")))
            .bearer_auth(&self.token).timeout(Duration::from_secs(240))
            .send().context("Ошибка скачивания")?)?;
        let mut file = std::fs::File::create(destination).context("Не удалось создать файл")?;
        std::io::copy(&mut response, &mut file).context("Ошибка записи скачанного файла")?;
        Ok(())
    }

    pub fn full_image_bytes(&self, file_id: &str) -> Result<Vec<u8>> {
        safe_file_id(file_id)?;
        const MAX_BYTES: usize = 12 * 1024 * 1024;
        let response = response_ok(self.client.get(self.url(&format!("/files/{file_id}")))
            .bearer_auth(&self.token).timeout(Duration::from_secs(30))
            .send().context("Ошибка загрузки изображения")?)?;
        if response.content_length().is_some_and(|len| len > MAX_BYTES as u64) {
            bail!("Изображение превышает лимит просмотра 12 МиБ");
        }
        let mut bytes = Vec::new();
        response.take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes).context("Не удалось прочитать изображение")?;
        if bytes.len() > MAX_BYTES { bail!("Изображение превышает лимит просмотра"); }
        Ok(bytes)
    }

    pub fn thumbnail_bytes(&self, file_id: &str) -> Result<Vec<u8>> {
        safe_file_id(file_id)?;
        for path in [format!("/files/{file_id}/preview"),
            format!("/files/{file_id}/thumbnail")] {
            if let Ok(bytes) = self.read_small_image(&path) {
                if matches!(image::guess_format(&bytes),
                    Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg |
                        image::ImageFormat::WebP | image::ImageFormat::Gif)) {
                    return Ok(bytes);
                }
            }
        }
        // Mattermost might not have generated a thumbnail yet (large JPEG,
        // delayed preview jobs, legacy files). Fall back to the original
        // only for supported raster images, and with a strict 6 MiB cap.
        let metadata = self.file_info(file_id)?;
        let ext = metadata.extension.to_ascii_lowercase();
        let allowed = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp")
            || matches!(metadata.mime_type.as_str(),
                "image/png" | "image/jpeg" | "image/gif" | "image/webp");
        if !allowed { bail!("Для формата файла недоступно превью"); }
        if metadata.size > 6 * 1024 * 1024 {
            bail!("Оригинал слишком большой для безопасного превью");
        }
        let response = response_ok(self.client.get(self.url(&format!("/files/{file_id}")))
            .bearer_auth(&self.token).timeout(Duration::from_secs(25))
            .send().context("Не удалось получить исходное изображение")?)?;
        const MAX: u64 = 6 * 1024 * 1024;
        if response.content_length().is_some_and(|size| size > MAX) {
            bail!("Превышен лимит резервного превью");
        }
        let mut bytes = Vec::new();
        response.take(MAX + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX {
            bail!("Превышен лимит резервного превью");
        }
        if !matches!(image::guess_format(&bytes),
            Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg |
                image::ImageFormat::WebP | image::ImageFormat::Gif)) {
            bail!("Ответ сервера не содержит поддерживаемое изображение");
        }
        Ok(bytes)
    }

    pub fn avatar_bytes(&self, user_id: &str) -> Result<Vec<u8>> {
        safe_file_id(user_id)?;
        self.read_small_image(&format!("/users/{user_id}/image"))
    }

    fn read_small_image(&self, path: &str) -> Result<Vec<u8>> {
        use std::io::Read;
        const MAX_SIZE: usize = 2 * 1024 * 1024;
        let response = response_ok(self.client.get(self.url(path))
            .bearer_auth(&self.token).timeout(Duration::from_secs(9))
            .send().context("Не удалось получить изображение")?)?;
        if response.content_length().is_some_and(|size| size > MAX_SIZE as u64) {
            bail!("Изображение превышает ограничение памяти");
        }
        let mut bytes = Vec::new();
        response.take((MAX_SIZE + 1) as u64)
            .read_to_end(&mut bytes).context("Ошибка чтения изображения")?;
        if bytes.len() > MAX_SIZE { bail!("Изображение слишком большое"); }
        Ok(bytes)
    }

    pub fn websocket_credentials(&self) -> (String, String) {
        let host = if self.base.starts_with("https://") {
            self.base.replacen("https://", "wss://", 1)
        } else {
            self.base.replacen("http://", "ws://", 1)
        };
        (format!("{host}/api/v4/websocket"), self.token.clone())
    }

    pub fn logout(&self) {
        if self.login_session {
            let _ = self.client.post(self.url("/users/logout"))
                .bearer_auth(&self.token).send();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize_base, emoji_name};
    use std::collections::HashMap;

    #[test]
    fn per_channel_notifications_preserve_unknown_fields_and_reject_invalid() {
        let old = HashMap::from([
            ("mark_unread".to_owned(), "all".to_owned()),
            ("desktop".to_owned(), "default".to_owned())
        ]);
        let props = super::merged_channel_notify_props(
            &old, "none", "default", "mention", "false").unwrap();
        assert_eq!(props.get("mark_unread").map(String::as_str), Some("all"));
        assert_eq!(props.get("desktop").map(String::as_str), Some("none"));
        assert_eq!(props.get("push").map(String::as_str), Some("mention"));
        assert_eq!(old.get("desktop").map(String::as_str), Some("default"));
        assert!(super::merged_channel_notify_props(
            &old, "invalid", "false", "none", "true").is_err());
    }

    #[test]
    fn account_notification_merge_preserves_unsupported_server_settings() {
        let mut original = HashMap::new();
        original.insert("mention_keys".into(), "confidential,private".into());
        original.insert("desktop_sound".into(), "true".into());
        original.insert("desktop".into(), "all".into());
        let merged = super::merged_notify_props(&original, "mention", "false", "none").unwrap();
        assert_eq!(merged.get("desktop").map(String::as_str), Some("mention"));
        assert_eq!(merged.get("push").map(String::as_str), Some("none"));
        assert_eq!(merged.get("email").map(String::as_str), Some("false"));
        assert_eq!(merged.get("mention_keys").map(String::as_str),
            Some("confidential,private"));
        assert_eq!(original.get("desktop").map(String::as_str), Some("all"));
        assert!(super::merged_notify_props(&original, "all", "bad", "none").is_err());
        assert!(super::merged_notify_props(&original, "all", "true", "default").is_err());
    }

    #[test]
    fn scheduled_update_preserves_context_and_rejects_invalid_text() {
        let post: crate::model::ScheduledPost = serde_json::from_str(
            r#"{"id":"schedule123","user_id":"owner","channel_id":"channel123","root_id":"thread1","message":"old","scheduled_at":1900000000000,"props":{"foo":"kept"},"file_ids":[]}"#
        ).unwrap();
        let at = chrono::Utc::now().timestamp_millis() + 3600_000;
        let payload = super::scheduled_edit_body(&post, "new", at).unwrap();
        assert_eq!(payload["message"], "new");
        assert_eq!(payload["props"]["foo"], "kept");
        assert_eq!(payload["root_id"], "thread1");
        assert_eq!(payload["channel_id"], "channel123");
        assert_eq!(payload["scheduled_at"].as_i64(), Some(at));
        assert!(super::scheduled_edit_body(&post, "", at).is_err());
        assert!(super::scheduled_edit_body(&post, "test", 0).is_err());
    }

    #[test]
    fn reorders_only_custom_sidebar_categories_and_keeps_all_ids() {
        let category = |id: &str, kind: &str| crate::model::SidebarCategory {
            id: id.into(), display_name: id.into(), kind: kind.into(),
            channel_ids: vec![], sorting: String::new(), collapsed: false
        };
        let original = crate::model::OrderedSidebarCategories {
            categories: vec![category("favorites", "favorites"),
                category("custom_a", "custom"), category("channels", "channels"),
                category("custom_b", "custom")],
            order: vec!["favorites".into(), "custom_a".into(), "channels".into()],
        };
        let order = super::sidebar_reordered_ids(&original, "custom_a", 1).unwrap();
        assert_eq!(order, ["favorites", "channels", "custom_a", "custom_b"]);
        assert_eq!(super::sidebar_reordered_ids(&original, "custom_b", -1)
            .unwrap(), ["favorites", "custom_a", "custom_b", "channels"]);
        assert!(super::sidebar_reordered_ids(&original, "channels", 1).is_err());
        assert!(super::sidebar_reordered_ids(&original, "custom_a", 0).is_err());
        assert!(super::sidebar_reordered_ids(&original, "custom_b", 1).is_err());
        assert_eq!(original.order.len(), 3); // Inputs were not mutated.
    }


    #[test]
    fn drag_drop_preserves_unknown_fields_and_other_categories() {
        let original = serde_json::json!({
            "order":["fav","cat","managed"],
            "categories":[
                {"id":"managed","type":"managed","channel_ids":["restricted"],"managed_by":"server"},
                {"id":"cat","type":"custom","channel_ids":["a","b","c","d"],
                    "sorting":"recent","collapsed":true,"detail":{"x":5}},
                {"id":"fav","type":"favorites","channel_ids":["z"],"sorting":"alpha"}
            ]
        });
        let next = super::sidebar_drop_channel_body(&original, "cat", "d", "b", true).unwrap();
        assert_eq!(next[0]["channel_ids"], serde_json::json!(["z"]));
        assert_eq!(next[1]["channel_ids"], serde_json::json!(["a","d","b","c"]));
        assert_eq!(next[1]["sorting"], "manual");
        assert_eq!(next[1]["detail"]["x"], 5);
        assert_eq!(next[1]["collapsed"], true);
        assert_eq!(next[2]["managed_by"], "server");
        assert_eq!(original["categories"][1]["channel_ids"],
            serde_json::json!(["a","b","c","d"]));
        let next = super::sidebar_drop_channel_body(&original, "cat", "a", "c", false).unwrap();
        assert_eq!(next[1]["channel_ids"], serde_json::json!(["b","c","a","d"]));
    }

    #[test]
    fn drag_drop_disallows_noops_managed_and_cross_category_injection() {
        let original = serde_json::json!({
            "categories":[
                {"id":"custom","type":"custom","channel_ids":["a","b","c"]},
                {"id":"managed","type":"managed","channel_ids":["z"]},
                {"id":"other","type":"custom","channel_ids":["d"]}
            ]
        });
        assert!(super::sidebar_drop_channel_body(&original,"custom","a","a",true).is_err());
        assert!(super::sidebar_drop_channel_body(&original,"custom","a","b",true).is_err());
        assert!(super::sidebar_drop_channel_body(&original,"managed","z","a",false).is_err());
        assert!(super::sidebar_drop_channel_body(&original,"custom","a","d",false).is_err());
        assert!(super::sidebar_drop_channel_body(&original,"custom","bad","b",true).is_err());
        assert!(super::sidebar_drop_channel_body(&original,"missing","a","b",true).is_err());
        let dup = serde_json::json!({"categories":[
            {"id":"custom","type":"custom","channel_ids":["a","b","b"]}]});
        assert!(super::sidebar_drop_channel_body(&dup,"custom","a","b",true).is_err());
    }

    #[test]
    fn cross_category_drop_preserves_metadata_and_inserts_before_after() {
        let original = serde_json::json!({
            "order":["mine","other","managed"],
            "categories":[
                {"id":"managed","type":"managed","channel_ids":["sys"],"managed":true},
                {"id":"other","type":"custom","channel_ids":["x","y"],"sorting":"alpha",
                    "other":{"keep":true}},
                {"id":"mine","type":"channels","channel_ids":["a","b"],"sorting":"recent",
                    "collapsed":true}
            ]
        });
        let moved = super::sidebar_cross_drop_body(
            &original,"mine","other","a",Some("y"),true).unwrap();
        assert_eq!(moved[0]["channel_ids"], serde_json::json!(["b"]));
        assert_eq!(moved[1]["channel_ids"], serde_json::json!(["x","a","y"]));
        assert_eq!(moved[1]["sorting"], "manual");
        assert_eq!(moved[1]["other"]["keep"], true);
        assert_eq!(moved[0]["sorting"], "recent");
        assert_eq!(moved[0]["collapsed"], true);
        assert_eq!(moved[2]["managed"], true);
        assert_eq!(original["categories"][2]["channel_ids"], serde_json::json!(["a","b"]));
        let after = super::sidebar_cross_drop_body(
            &original,"mine","other","b",Some("x"),false).unwrap();
        assert_eq!(after[1]["channel_ids"], serde_json::json!(["x","b","y"]));
        let append = super::sidebar_cross_drop_body(
            &original,"mine","other","a",None,false).unwrap();
        assert_eq!(append[1]["channel_ids"], serde_json::json!(["x","y","a"]));
    }

    #[test]
    fn cross_category_drop_rejects_managed_duplicates_and_invalid_targets() {
        let original = serde_json::json!({"categories":[
            {"id":"source","type":"custom","channel_ids":["a"]},
            {"id":"target","type":"channels","channel_ids":["x","y"]},
            {"id":"managed","type":"managed","channel_ids":["sys"]},
            {"id":"fav","type":"favorites","channel_ids":[]}
        ]});
        let move_it = |from:&str,to:&str,id:&str,anchor:Option<&str>| {
            super::sidebar_cross_drop_body(&original,from,to,id,anchor,true)
        };
        assert!(move_it("source","source","a",None).is_err());
        assert!(move_it("managed","target","sys",None).is_err());
        assert!(move_it("source","managed","a",None).is_err());
        assert!(move_it("fav","target","a",None).is_err());
        assert!(move_it("source","fav","a",None).is_err());
        assert!(move_it("source","target","missing",None).is_err());
        assert!(move_it("source","target","a",Some("missing")).is_err());
        assert!(move_it("source","target","a",Some("a")).is_err());
        let duplicated = serde_json::json!({"categories":[
            {"id":"source","type":"custom","channel_ids":["a","a"]},
            {"id":"target","type":"custom","channel_ids":["x"]}]});
        assert!(super::sidebar_cross_drop_body(
            &duplicated,"source","target","a",None,false).is_err());
    }

    #[test]
    fn manual_order_changes_only_selected_category_and_keeps_unknown_fields() {
        let original = serde_json::json!({
            "order": ["favorites", "mine", "managed"],
            "categories": [
                {"id":"managed","type":"managed","channel_ids":["remote"],"policy":"keep"},
                {"id":"mine","type":"custom","channel_ids":["a","b","c"],
                    "sorting":"recent","collapsed":true,"extra":{"nested":1}},
                {"id":"favorites","type":"favorites","channel_ids":["d"],"sorting":"alpha"}
            ]
        });
        let out = super::sidebar_reorder_channel_body(&original, "mine", "b", -1).unwrap();
        assert_eq!(out[0]["id"], "favorites");
        assert_eq!(out[1]["channel_ids"], serde_json::json!(["b","a","c"]));
        assert_eq!(out[1]["sorting"], "manual");
        assert_eq!(out[1]["extra"]["nested"], 1);
        assert_eq!(out[1]["collapsed"], true);
        assert_eq!(out[2]["policy"], "keep");
        assert_eq!(original["categories"][1]["channel_ids"], serde_json::json!(["a","b","c"]));
        assert!(super::sidebar_reorder_channel_body(&original, "managed", "remote", 1).is_err());
        assert!(super::sidebar_reorder_channel_body(&original, "mine", "missing", 1).is_err());
        assert!(super::sidebar_reorder_channel_body(&original, "mine", "b", 0).is_err());
    }

    #[test]
    fn manual_order_first_last_boundaries_and_same_position() {
        let current = serde_json::json!({
            "categories":[{"id":"a","type":"channels","channel_ids":["one","two","three"]}]
        });
        let first = super::sidebar_reorder_channel_body(&current, "a", "three", -2).unwrap();
        assert_eq!(first[0]["channel_ids"], serde_json::json!(["three","one","two"]));
        let last = super::sidebar_reorder_channel_body(&current, "a", "one", 2).unwrap();
        assert_eq!(last[0]["channel_ids"], serde_json::json!(["two","three","one"]));
        assert!(super::sidebar_reorder_channel_body(&current, "a", "one", -1).is_err());
        assert!(super::sidebar_reorder_channel_body(&current, "a", "three", 1).is_err());
        assert!(super::sidebar_reorder_channel_body(&current, "a", "one", -2).is_err());
        let duplicate = serde_json::json!({
            "categories":[{"id":"a","type":"custom","channel_ids":["one","one"]}]
        });
        assert!(super::sidebar_reorder_channel_body(&duplicate, "a", "one", 1).is_err());
    }

    #[test]
    fn category_sorting_preserves_unrelated_fields_and_managed_categories() {
        let current = serde_json::json!({
            "order":["custom","dm","managed"],
            "categories":[
                {"id":"managed","type":"managed","channel_ids":["x"],"lock":true},
                {"id":"dm","type":"direct_messages","channel_ids":["d"],"sorting":"recent"},
                {"id":"custom","type":"custom","channel_ids":["a","b"],"sort_order":40,
                    "sorting":"alpha","collapsed":true}
            ]
        });
        let out = super::sidebar_sort_body(&current, "custom", "manual").unwrap();
        assert_eq!(out[0]["id"], "custom");
        assert_eq!(out[0]["sorting"], "manual");
        assert_eq!(out[0]["sort_order"], 40);
        assert_eq!(out[0]["channel_ids"], serde_json::json!(["a","b"]));
        assert_eq!(out[1]["sorting"], "recent");
        assert_eq!(out[2]["lock"], true);
        assert_eq!(super::sidebar_sort_body(&current, "dm", "alpha").unwrap()[1]["sorting"], "alpha");
        assert!(super::sidebar_sort_body(&current, "dm", "manual").is_err());
        assert!(super::sidebar_sort_body(&current, "managed", "alpha").is_err());
        assert!(super::sidebar_sort_body(&current, "custom", "unknown").is_err());
        assert!(super::sidebar_sort_body(&current, "other", "alpha").is_err());
    }

    #[test]
    fn moving_channel_preserves_order_and_unknown_category_fields() {
        let input = serde_json::json!({
            "order": ["default", "custom1"],
            "categories": [
                {"id":"custom1","type":"custom","channel_ids":["a"],"collapsed":true},
                {"id":"default","type":"channels","channel_ids":["b","c"],"sorting":"recent"}
            ]
        });
        let moved = super::sidebar_move_body(&input, "b", "custom1").unwrap();
        assert_eq!(moved[0]["id"], "default");
        assert_eq!(moved[0]["sorting"], "recent");
        assert_eq!(moved[0]["channel_ids"], serde_json::json!(["c"]));
        assert_eq!(moved[1]["channel_ids"], serde_json::json!(["a", "b"]));
        assert_eq!(moved[1]["collapsed"], true);
        assert_eq!(input["categories"][1]["channel_ids"],
            serde_json::json!(["b", "c"]));
        assert!(super::sidebar_move_body(&input, "b", "missing").is_err());
        assert!(super::sidebar_move_body(&input, "missing", "custom1").is_err());
        let managed = serde_json::json!({
            "categories": [
                {"id":"managed","type":"managed","channel_ids":["b"]},
                {"id":"custom1","type":"custom","channel_ids":[]}
            ]
        });
        assert!(super::sidebar_move_body(&managed, "b", "custom1").is_err());
    }

    #[test]
    fn category_names_are_validated_and_rename_keeps_channel_assignments() {
        assert!(super::valid_category_title(" Рабочие ").is_ok());
        assert!(super::valid_category_title("\n").is_err());
        assert!(super::valid_category_title("a\nb").is_err());
        assert!(super::valid_category_title(&"a".repeat(65)).is_err());
        let custom = crate::model::SidebarCategory {
            id: "cat1".into(), display_name: "Old".into(), kind: "custom".into(),
            channel_ids: vec!["one".into(), "two".into()], sorting: String::new(), collapsed: true
        };
        let body = super::renamed_sidebar_body("user", "team", &custom, "New").unwrap();
        assert_eq!(body["display_name"], "New");
        assert_eq!(body["collapsed"], true);
        assert_eq!(body["channel_ids"], serde_json::json!(["one", "two"]));
        let builtin = crate::model::SidebarCategory {
            kind: "channels".into(), ..custom
        };
        assert!(super::renamed_sidebar_body("user", "team", &builtin, "No").is_err());
    }

    #[test]
    fn sidebar_collapse_body_preserves_channels_and_category_type() {
        let category = crate::model::SidebarCategory {
            id: "cat1".into(), kind: "custom".into(),
            display_name: "Мои каналы".into(),
            channel_ids: vec!["ch1".into(), "ch2".into()],
            sorting: "manual".into(), collapsed: false,
        };
        let before = category.channel_ids.clone();
        let body = super::sidebar_collapse_body("user1", "team1", &category, true).unwrap();
        assert_eq!(body["collapsed"], true);
        assert_eq!(body["type"], "custom");
        assert_eq!(body["sorting"], "manual");
        assert_eq!(body["channel_ids"], serde_json::json!(["ch1", "ch2"]));
        assert_eq!(category.channel_ids, before);
        assert!(!category.collapsed);
        assert!(super::sidebar_collapse_body("user1", "../", &category, true).is_err());
    }

    #[test]
    fn followed_thread_paging_is_strictly_bounded() {
        assert_eq!(super::FOLLOWED_THREADS_PAGE_SIZE * super::FOLLOWED_THREADS_MAX_PAGES, 240);
        assert!(super::validate_followed_page(0).is_ok());
        assert!(super::validate_followed_page(5).is_ok());
        assert!(super::validate_followed_page(6).is_err());
        assert!(super::validate_followed_page(usize::MAX).is_err());
    }

    #[test]
    fn attachment_validation_rejects_empty_and_too_many() {
        assert!(super::validate_attachment_paths(&[]).is_err());
        let too_many = vec![std::path::PathBuf::from("arbitrary"); 6];
        assert!(super::validate_attachment_paths(&too_many).is_err());
    }

    #[test]
    fn validates_bookmark_urls_and_names() {
        assert!(super::validate_bookmark("Описание", "https://example.com/path").is_ok());
        assert!(super::validate_bookmark("Тест", "http://localhost/").is_ok());
        assert!(super::validate_bookmark(" ", "https://example.com").is_err());
        assert!(super::validate_bookmark("Тест", "file:///C:/private").is_err());
        assert!(super::validate_bookmark("Тест", "javascript:alert(1)").is_err());
        assert!(super::validate_bookmark("Тест", "https://alice:secret@example.com").is_err());
    }

    #[test]
    fn normalizes_and_checks_emoji_short_names() {
        assert_eq!(emoji_name(":thumbsup:").unwrap(), "thumbsup");
        assert!(emoji_name("custom_emoji-2026").is_ok());
        assert!(emoji_name("../bad").is_err());
        assert!(emoji_name("").is_err());
        assert!(emoji_name(&"a".repeat(65)).is_err());
    }

    #[test]
    fn denies_remote_plain_http() { assert!(normalize_base("http://example.com").is_err()); }

    #[test]
    fn allows_https() { assert_eq!(normalize_base("https://mm.example.com/" ).unwrap(), "https://mm.example.com"); }

    #[test]
    fn permits_local_dev_http() { assert!(normalize_base("http://localhost:8065").is_ok()); }

    #[test]
    fn denies_remote_http_even_with_port() { assert!(normalize_base("http://test.example:8065").is_err()); }

    #[test]
    fn rejects_url_with_credentials() { assert!(normalize_base("https://someone:secret@example.com").is_err()); }

    #[test]
    fn rejects_url_with_query() { assert!(normalize_base("https://example.com/?token=xyz").is_err()); }

    #[test]
    fn rejects_url_with_fragment() { assert!(normalize_base("https://example.com/#fragment").is_err()); }
}
