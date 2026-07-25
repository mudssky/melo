use rusqlite::{Connection, types::ValueRef};
use serde_json::{Map, Value};
use sqlparser::ast::{Query, SetExpr, Statement};
use sqlparser::dialect::SQLiteDialect;
use sqlparser::parser::Parser;

use crate::core::config::settings::Settings;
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

    let result = execute_readonly_query(path, &validated, effective_limit)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&result).map_err(|err| MeloError::Message(err.to_string()))?
    );
    Ok(())
}

/// 规范化 limit：拒绝 0，并钳制到硬上限。
///
/// # 参数
/// - `limit`：命令行传入的行数上限
///
/// # 返回值
/// - `MeloResult<usize>`：生效后的 limit
pub fn normalize_limit(limit: usize) -> MeloResult<usize> {
    if limit == 0 {
        return Err(MeloError::Message(
            "query limit must be greater than 0".to_string(),
        ));
    }
    Ok(limit.min(MAX_QUERY_LIMIT))
}

/// 校验 SQL 是否为单条只读 SELECT，并拒绝锁/写操作语义。
///
/// # 参数
/// - `sql`：原始 SQL
///
/// # 返回值
/// - `MeloResult<String>`：通过校验的 SQL 原文（trim 后）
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
///
/// # 参数
/// - `query`：已解析的查询 AST
///
/// # 返回值
/// - `MeloResult<()>`：通过校验时为 Ok
fn ensure_query_is_readonly(query: &Query) -> MeloResult<()> {
    if !query.locks.is_empty() {
        // SELECT ... FOR UPDATE / FOR SHARE 都不是只读维护查询需要的语义。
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
///
/// # 参数
/// - `expr`：查询主体
///
/// # 返回值
/// - `MeloResult<()>`：通过校验时为 Ok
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

/// 在本地 SQLite 上执行已校验的只读查询，并按 limit 截断。
///
/// # 参数
/// - `path`：数据库文件路径
/// - `sql`：已通过白名单的 SQL
/// - `limit`：最大返回行数
///
/// # 返回值
/// - `MeloResult<Value>`：JSON 友好的结果对象
pub fn execute_readonly_query(
    path: &std::path::Path,
    sql: &str,
    limit: usize,
) -> MeloResult<Value> {
    let conn = Connection::open(path)
        .map_err(|err| MeloError::Message(format!("failed to open database: {err}")))?;

    // 防御性：即便解析器漏网，也用 query_only 阻止写事务。
    conn.pragma_update(None, "query_only", true)
        .map_err(|err| MeloError::Message(format!("failed to enable query_only: {err}")))?;

    let mut stmt = conn
        .prepare(sql)
        .map_err(|err| MeloError::Message(format!("failed to prepare SQL: {err}")))?;

    let columns: Vec<String> = stmt
        .column_names()
        .iter()
        .map(|name| (*name).to_string())
        .collect();

    let mut rows = stmt
        .query([])
        .map_err(|err| MeloError::Message(format!("failed to execute SQL: {err}")))?;

    let mut result_rows: Vec<Value> = Vec::new();
    let mut truncated = false;

    while let Some(row) = rows
        .next()
        .map_err(|err| MeloError::Message(format!("failed to read row: {err}")))?
    {
        if result_rows.len() >= limit {
            truncated = true;
            break;
        }

        let mut object = Map::new();
        for (index, column) in columns.iter().enumerate() {
            let value = row.get_ref(index).map_err(|err| {
                MeloError::Message(format!("failed to read column {column}: {err}"))
            })?;
            object.insert(column.clone(), sqlite_value_to_json(value));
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

/// 将 rusqlite 列值转为 JSON。
///
/// # 参数
/// - `value`：SQLite 值引用
///
/// # 返回值
/// - `Value`：对应的 serde_json 值
fn sqlite_value_to_json(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(v) => Value::from(v),
        ValueRef::Real(v) => serde_json::Number::from_f64(v)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        ValueRef::Text(v) => Value::String(String::from_utf8_lossy(v).into_owned()),
        ValueRef::Blob(v) => {
            // Blob 以 base64 文本输出，避免二进制污染终端。
            Value::String(format!("base64:{}", base64_encode(v)))
        }
    }
}

/// 极简 base64 编码，避免额外依赖。
///
/// # 参数
/// - `bytes`：原始字节
///
/// # 返回值
/// - `String`：base64 文本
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
///
/// # 参数
/// - `statement`：任意 AST 语句
///
/// # 返回值
/// - `&'static str`：类型标签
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
