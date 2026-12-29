use futures_util::{StreamExt, TryStreamExt};
use serde_json::{Map, Value};
use sqlparser::ast::{Query, SetExpr, Statement};
use sqlparser::dialect::SQLiteDialect;
use sqlparser::parser::Parser;
use sqlx::{Column, Row, TypeInfo, ValueRef};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect_readonly;
use crate::core::error::{MeloError, MeloResult};

/// 默认返回行数上限。
pub const DEFAULT_QUERY_LIMIT: usize = 100;
/// 硬性最大返回行数，防止误操作拖垮终端。
pub const MAX_QUERY_LIMIT: usize = 10_000;

/// 执行只读 `db query` 子命令。
///
/// # 参数
/// - `sql`：用户输入的 SQL 文本
/// - `limit`：最大返回行数
///
/// # 返回值
/// - `MeloResult<()>`：成功时把 JSON 结果打印到 stdout
pub async fn run_db_query(sql: &str, limit: usize) -> MeloResult<()> {
    let settings = Settings::load()?;
    let effective_limit = normalize_limit(limit)?;
    let validated = validate_readonly_select(sql)?;
    let path = settings.database.path.as_std_path();
    if !path.exists() {
        return Err(MeloError::Message(format!(
            "database file missing: {}",
            settings.database.path
        )));
    }

    let result = execute_readonly_query(path, &validated, effective_limit).await?;
    println!(
        "{}",
        serde_json::to_string_pretty(&result).map_err(|err| MeloError::Message(err.to_string()))?
    );
    Ok(())
}

/// 规范化 limit：拒绝 0，并钳制到硬上限。
pub fn normalize_limit(limit: usize) -> MeloResult<usize> {
    if limit == 0 {
        return Err(MeloError::Message(
            "query limit must be greater than 0".to_string(),
        ));
    }
    Ok(limit.min(MAX_QUERY_LIMIT))
}

/// 校验 SQL 是否为单条只读 SELECT，并拒绝锁/写操作语义。
pub fn validate_readonly_select(sql: &str) -> MeloResult<String> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Err(MeloError::Message("SQL must not be empty".to_string()));
    }

    let dialect = SQLiteDialect {};
    let statements = Parser::parse_sql(&dialect, trimmed)
        .map_err(|err| MeloError::Message(format!("invalid SQL: {err}")))?;

    if statements.len() != 1 {
        return Err(MeloError::Message(
            "only a single SELECT statement is allowed".to_string(),
        ));
    }

    match &statements[0] {
        Statement::Query(query) => {
            ensure_query_is_readonly(query)?;
            Ok(trimmed.to_string())
        }
        other => Err(MeloError::Message(format!(
            "only SELECT is allowed, got non-select statement: {}",
            statement_kind(other)
        ))),
    }
}

/// 确保 Query AST 不包含写锁 / 非 SELECT 主体。
fn ensure_query_is_readonly(query: &Query) -> MeloResult<()> {
    if !query.locks.is_empty() {
        return Err(MeloError::Message(
            "SELECT with locking clause (FOR UPDATE/SHARE) is not allowed".to_string(),
        ));
    }

    if query.for_clause.is_some() {
        return Err(MeloError::Message(
            "SELECT with FOR clause is not allowed".to_string(),
        ));
    }

    if !query.pipe_operators.is_empty() {
        return Err(MeloError::Message(
            "pipe operators are not allowed in db query".to_string(),
        ));
    }

    ensure_set_expr_readonly(query.body.as_ref())
}

/// 递归检查 SetExpr 是否只包含 SELECT / 集合运算 / VALUES。
fn ensure_set_expr_readonly(expr: &SetExpr) -> MeloResult<()> {
    match expr {
        SetExpr::Select(_) | SetExpr::Values(_) | SetExpr::Table(_) => Ok(()),
        SetExpr::Query(inner) => ensure_query_is_readonly(inner),
        SetExpr::SetOperation { left, right, .. } => {
            ensure_set_expr_readonly(left.as_ref())?;
            ensure_set_expr_readonly(right.as_ref())
        }
        other => Err(MeloError::Message(format!(
            "unsupported query body for read-only execution: {other}"
        ))),
    }
}

/// 在本地 SQLite 上通过 `sqlx` 只读连接池执行已校验的只读查询，并按 limit 截断。
///
/// # 参数
/// - `path`：数据库文件路径
/// - `sql`：已通过白名单的 SQL
/// - `limit`：最大返回行数
///
/// # 返回值
/// - `MeloResult<Value>`：JSON 友好的结果对象
pub async fn execute_readonly_query(
    path: &std::path::Path,
    sql: &str,
    limit: usize,
) -> MeloResult<Value> {
    let pool = connect_readonly(path)
        .await
        .map_err(|err| MeloError::Message(format!("failed to open database: {err}")))?;

    // 防御性：即便解析器漏网，也在会话层开启 query_only 阻止写事务。
    sqlx::query("PRAGMA query_only = ON")
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(format!("failed to enable query_only: {err}")))?;

    // 已通过上游 sqlparser 校验为单条只读 SELECT 且开启了 SQLite `PRAGMA query_only = ON`。
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.to_string()))
        .fetch(&pool)
        .take(limit.saturating_add(1))
        .try_collect::<Vec<_>>()
        .await
        .map_err(|err| MeloError::Message(format!("failed to execute SQL: {err}")))?;

    let columns: Vec<String> = rows
        .first()
        .map(|row| {
            row.columns()
                .iter()
                .map(|col| col.name().to_string())
                .collect()
        })
        .unwrap_or_default();

    let truncated = rows.len() > limit;
    let mut result_rows: Vec<Value> = Vec::with_capacity(rows.len().min(limit));

    for row in rows.into_iter().take(limit) {
        let mut object = Map::new();
        for (index, column) in columns.iter().enumerate() {
            object.insert(column.clone(), sqlite_row_value_to_json(&row, index));
        }
        result_rows.push(Value::Object(object));
    }

    Ok(serde_json::json!({
        "ok": true,
        "columns": columns,
        "rows": result_rows,
        "count": result_rows.len(),
        "limit": limit,
        "truncated": truncated,
    }))
}

/// 将 `sqlx::sqlite::SqliteRow` 单元格动态转换为 `serde_json::Value`。
fn sqlite_row_value_to_json(row: &sqlx::sqlite::SqliteRow, index: usize) -> Value {
    let Ok(raw) = row.try_get_raw(index) else {
        return Value::Null;
    };
    if raw.is_null() {
        return Value::Null;
    }

    match raw.type_info().name() {
        "INTEGER" => row
            .try_get::<i64, _>(index)
            .map(Value::from)
            .unwrap_or(Value::Null),
        "REAL" => row
            .try_get::<f64, _>(index)
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        "TEXT" => row
            .try_get::<String, _>(index)
            .map(Value::String)
            .unwrap_or(Value::Null),
        "BLOB" => row
            .try_get::<Vec<u8>, _>(index)
            .map(|bytes| Value::String(format!("base64:{}", base64_encode(&bytes))))
            .unwrap_or(Value::Null),
        _ => {
            if let Ok(v) = row.try_get::<i64, _>(index) {
                Value::from(v)
            } else if let Ok(v) = row.try_get::<f64, _>(index) {
                serde_json::Number::from_f64(v)
                    .map(Value::Number)
                    .unwrap_or(Value::Null)
            } else if let Ok(v) = row.try_get::<String, _>(index) {
                Value::String(v)
            } else if let Ok(bytes) = row.try_get::<Vec<u8>, _>(index) {
                Value::String(format!("base64:{}", base64_encode(&bytes)))
            } else {
                Value::Null
            }
        }
    }
}

/// 极简 base64 编码，避免额外依赖。
fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// 返回语句类型短名，便于错误信息阅读。
fn statement_kind(statement: &Statement) -> &'static str {
    match statement {
        Statement::Query(_) => "SELECT",
        Statement::Insert(_) => "INSERT",
        Statement::Update(_) => "UPDATE",
        Statement::Delete(_) => "DELETE",
        Statement::CreateTable(_) => "CREATE TABLE",
        Statement::CreateIndex(_) => "CREATE INDEX",
        Statement::CreateView(_) => "CREATE VIEW",
        Statement::Drop { .. } => "DROP",
        Statement::AlterTable(_) => "ALTER TABLE",
        Statement::Truncate(_) => "TRUNCATE",
        Statement::Pragma { .. } => "PRAGMA",
        Statement::AttachDatabase { .. } | Statement::AttachDuckDBDatabase { .. } => "ATTACH",
        Statement::Copy { .. } => "COPY",
        Statement::Call(_) => "CALL",
        Statement::Explain { .. } => "EXPLAIN",
        _ => "OTHER",
    }
}

#[cfg(test)]
mod tests;
