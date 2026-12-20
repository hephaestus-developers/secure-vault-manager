//! # database
//!
//! Các hệ quản trị cơ sở dữ liệu ứng dụng nhận biết: tên hiển thị, cổng mặc định và
//! địa chỉ mẫu của trang quản trị. `dbType` vẫn nhận mọi giá trị khác do người dùng gõ.

/// Một hệ quản trị cơ sở dữ liệu đã biết.
#[derive(Debug, PartialEq, Eq)]
pub struct DatabaseEngine {
    /// Định danh lưu trong `dbType`.
    pub id: &'static str,
    pub name: &'static str,
    /// Cách viết khác của `id` và `name`, chữ thường.
    aliases: &'static [&'static str],
    /// Cổng mặc định; `0` khi không kết nối qua mạng.
    pub default_port: u16,
    /// Địa chỉ mẫu của trang quản trị thường dùng.
    pub console_url: &'static str,
}

const fn engine(
    id: &'static str,
    name: &'static str,
    aliases: &'static [&'static str],
    default_port: u16,
    console_url: &'static str,
) -> DatabaseEngine {
    DatabaseEngine {
        id,
        name,
        aliases,
        default_port,
        console_url,
    }
}

/// Mọi hệ đã biết, theo thứ tự hiển thị.
pub static DATABASE_ENGINES: [DatabaseEngine; 13] = [
    engine(
        "postgresql",
        "PostgreSQL",
        &["postgres", "pgsql"],
        5432,
        "https://pgadmin.example.com",
    ),
    engine(
        "mysql",
        "MySQL",
        &[],
        3306,
        "https://phpmyadmin.example.com",
    ),
    engine(
        "mariadb",
        "MariaDB",
        &[],
        3306,
        "https://phpmyadmin.example.com",
    ),
    engine(
        "sqlserver",
        "SQL Server",
        &["mssql", "microsoft sql server"],
        1433,
        "https://adminer.example.com",
    ),
    engine(
        "oracle",
        "Oracle",
        &["oracle database"],
        1521,
        "https://oracle.example.com:5500/em",
    ),
    engine(
        "sqlite",
        "SQLite",
        &["sqlite3"],
        0,
        "https://adminer.example.com",
    ),
    engine(
        "mongodb",
        "MongoDB",
        &["mongo"],
        27017,
        "https://mongo-express.example.com:8081",
    ),
    engine(
        "redis",
        "Redis",
        &[],
        6379,
        "https://redisinsight.example.com:5540",
    ),
    engine(
        "elasticsearch",
        "Elasticsearch",
        &["elastic"],
        9200,
        "https://kibana.example.com:5601",
    ),
    engine(
        "opensearch",
        "OpenSearch",
        &[],
        9200,
        "https://dashboards.example.com:5601",
    ),
    engine(
        "clickhouse",
        "ClickHouse",
        &[],
        8123,
        "https://clickhouse.example.com:8443/play",
    ),
    engine(
        "cassandra",
        "Cassandra",
        &["apache cassandra"],
        9042,
        "https://cassandra.example.com",
    ),
    engine(
        "minio",
        "MinIO",
        &[],
        9000,
        "https://minio.example.com:9001",
    ),
];

impl DatabaseEngine {
    /// Hệ có định danh, tên hoặc cách viết khác là `text`, không phân biệt hoa thường.
    pub fn find(text: &str) -> Option<&'static Self> {
        let text = text.trim().to_lowercase();
        DATABASE_ENGINES.iter().find(|e| {
            e.id == text || e.name.to_lowercase() == text || e.aliases.contains(&text.as_str())
        })
    }

    /// Cổng sau khi đổi từ hệ `previous` sang hệ này: cổng trống hoặc cổng mặc định
    /// của hệ cũ được thay bằng cổng mặc định mới, cổng tự đặt thì giữ nguyên. Trước đây
    /// mọi mục mới đều mang sẵn cổng 5432, nên khi chưa rõ hệ cũ thì 5432 là cổng mặc định.
    pub fn port_replacing(&self, previous: Option<&Self>, port: i32) -> i32 {
        let untouched = previous.map_or(5432, |p| p.default_port);
        if port <= 0 || port == i32::from(untouched) {
            i32::from(self.default_port)
        } else {
            port
        }
    }
}

/// Giá trị lưu vào `dbType` cho `text`: định danh của hệ đã biết, hoặc chính `text`.
pub fn database_type_id(text: &str) -> String {
    DatabaseEngine::find(text).map_or_else(|| text.trim().to_string(), |e| e.id.to_string())
}

/// Tên hiển thị của giá trị `dbType`; giá trị lạ giữ nguyên.
pub fn database_type_name(db_type: &str) -> String {
    DatabaseEngine::find(db_type).map_or_else(|| db_type.to_string(), |e| e.name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_are_found_by_every_spelling_and_unknown_ones_are_kept() {
        for e in &DATABASE_ENGINES {
            for text in [e.id, e.name].into_iter().chain(e.aliases.iter().copied()) {
                let found = DatabaseEngine::find(&format!(" {} ", text.to_uppercase()));
                assert_eq!(found.map(|f| f.id), Some(e.id), "{text}");
            }
            assert_eq!(database_type_id(&database_type_name(e.id)), e.id);
        }
        assert_eq!(database_type_id(" Firebird 4 "), "Firebird 4");
        assert_eq!(database_type_name("Firebird 4"), "Firebird 4");
        assert!(DatabaseEngine::find("").is_none());
    }

    #[test]
    fn only_untouched_ports_follow_the_engine() {
        let find = |id| DatabaseEngine::find(id).unwrap();
        let (mysql, oracle, sqlite) = (find("mysql"), find("oracle"), find("sqlite"));
        assert_eq!(oracle.port_replacing(None, 0), 1521);
        assert_eq!(oracle.port_replacing(Some(mysql), 3306), 1521);
        assert_eq!(oracle.port_replacing(Some(mysql), 3307), 3307);
        assert_eq!(oracle.port_replacing(None, 3306), 3306);
        assert_eq!(oracle.port_replacing(None, 5432), 1521);
        assert_eq!(oracle.port_replacing(Some(mysql), 5432), 5432);
        assert_eq!(sqlite.port_replacing(Some(mysql), 3306), 0);
    }
}
