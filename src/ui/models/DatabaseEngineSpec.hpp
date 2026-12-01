/**
 * @file ui/models/DatabaseEngineSpec.hpp
 * @brief Bảng đặc tả 12 Database Engine chuẩn, bộ trường gợi ý và hàm sinh
 * Connection URI / CLI command.
 */

#pragma once

#include "VaultItem.hpp"

#include <QList>
#include <QObject>
#include <QString>
#include <QUrl>

namespace svm::models {

struct DatabaseRecommendedField {
  QString label;
  QString defaultValue;
  CustomFieldKind kind{CustomFieldKind::Text};
};

struct DatabaseEngineSpec {
  QString id;
  QString displayName;
  int defaultPort{5432};
  QString hostLabel;
  QString hostPlaceholder;
  QString portLabel;
  QString portPlaceholder;
  QString nameLabel;
  QString namePlaceholder;
  QString userLabel;
  QString userPlaceholder;
  QString passwordLabel;
  QString passwordPlaceholder;
  QString webUiLabel;
  QString webUiPlaceholder;
  QList<DatabaseRecommendedField> recommendedFields;
};

inline const QList<DatabaseEngineSpec> &databaseEngineSpecs() {
  static const QList<DatabaseEngineSpec> specs = {
      {
          QStringLiteral("postgresql"),
          QStringLiteral("PostgreSQL"),
          5432,
          QObject::tr("Database Host"),
          QStringLiteral("pg.internal.net"),
          QObject::tr("Database Port"),
          QStringLiteral("5432"),
          QObject::tr("Database Name"),
          QStringLiteral("production_db"),
          QObject::tr("Database User"),
          QStringLiteral("postgres"),
          QObject::tr("Database Password"),
          QStringLiteral("pg_password"),
          QObject::tr("Web Admin URL (pgAdmin / Adminer)"),
          QStringLiteral("https://pgadmin.internal"),
          {
              {QStringLiteral("Schema"), QStringLiteral("public"),
               CustomFieldKind::Text},
              {QStringLiteral("SSL/TLS Mode"), QStringLiteral("require"),
               CustomFieldKind::Text},
              {QStringLiteral("Host Alias"), QString(), CustomFieldKind::Text},
              {QStringLiteral("SSH Bastion"), QString(), CustomFieldKind::Text},
          },
      },
      {
          QStringLiteral("mysql"),
          QStringLiteral("MySQL"),
          3306,
          QObject::tr("Database Host"),
          QStringLiteral("mysql.internal.net"),
          QObject::tr("Database Port"),
          QStringLiteral("3306"),
          QObject::tr("Database Name"),
          QStringLiteral("app_prod"),
          QObject::tr("Database User"),
          QStringLiteral("root"),
          QObject::tr("Database Password"),
          QStringLiteral("mysql_password"),
          QObject::tr("Web Admin URL (phpMyAdmin / Adminer)"),
          QStringLiteral("https://pma.internal"),
          {
              {QStringLiteral("Host Alias"), QString(), CustomFieldKind::Text},
              {QStringLiteral("SSL/TLS Mode"), QStringLiteral("REQUIRED"),
               CustomFieldKind::Text},
              {QStringLiteral("SSH Bastion"), QString(), CustomFieldKind::Text},
          },
      },
      {
          QStringLiteral("mariadb"),
          QStringLiteral("MariaDB"),
          3306,
          QObject::tr("Database Host"),
          QStringLiteral("mariadb.internal.net"),
          QObject::tr("Database Port"),
          QStringLiteral("3306"),
          QObject::tr("Database Name"),
          QStringLiteral("app_db"),
          QObject::tr("Database User"),
          QStringLiteral("mariadb"),
          QObject::tr("Database Password"),
          QStringLiteral("mariadb_password"),
          QObject::tr("Web Admin URL (phpMyAdmin / Adminer)"),
          QStringLiteral("https://pma.internal"),
          {
              {QStringLiteral("Host Alias"), QString(), CustomFieldKind::Text},
              {QStringLiteral("SSL/TLS Mode"), QStringLiteral("REQUIRED"),
               CustomFieldKind::Text},
              {QStringLiteral("SSH Bastion"), QString(), CustomFieldKind::Text},
          },
      },
      {
          QStringLiteral("redis"),
          QStringLiteral("Redis / Valkey"),
          6379,
          QObject::tr("Redis Host"),
          QStringLiteral("redis.internal.net"),
          QObject::tr("Redis Port"),
          QStringLiteral("6379"),
          QObject::tr("DB Index (0-15)"),
          QStringLiteral("0"),
          QObject::tr("ACL Username (Optional)"),
          QStringLiteral("default"),
          QObject::tr("Auth Password"),
          QStringLiteral("redis_auth"),
          QObject::tr("Web Console URL (RedisInsight)"),
          QStringLiteral("https://redis-insight.internal"),
          {
              {QStringLiteral("TLS Enabled"), QStringLiteral("false"),
               CustomFieldKind::Boolean},
              {QStringLiteral("Host Alias"), QString(), CustomFieldKind::Text},
              {QStringLiteral("SSH Bastion"), QString(), CustomFieldKind::Text},
          },
      },
      {
          QStringLiteral("mongodb"),
          QStringLiteral("MongoDB"),
          27017,
          QObject::tr("Host / Cluster"),
          QStringLiteral("mongo.internal.net"),
          QObject::tr("Port"),
          QStringLiteral("27017"),
          QObject::tr("Database Name"),
          QStringLiteral("app_db"),
          QObject::tr("Username"),
          QStringLiteral("mongo_admin"),
          QObject::tr("Password"),
          QStringLiteral("mongo_password"),
          QObject::tr("Web Admin URL (Mongo Express / Compass)"),
          QStringLiteral("https://mongo-express.internal"),
          {
              {QStringLiteral("Auth Database"), QStringLiteral("admin"),
               CustomFieldKind::Text},
              {QStringLiteral("Replica Set"), QString(), CustomFieldKind::Text},
              {QStringLiteral("TLS Enabled"), QStringLiteral("true"),
               CustomFieldKind::Boolean},
              {QStringLiteral("Host Alias"), QString(), CustomFieldKind::Text},
          },
      },
      {
          QStringLiteral("elasticsearch"),
          QStringLiteral("Elasticsearch / OpenSearch"),
          9200,
          QObject::tr("Cluster Host / Endpoint"),
          QStringLiteral("es.internal.net"),
          QObject::tr("HTTP Port"),
          QStringLiteral("9200"),
          QObject::tr("Cluster / Default Index"),
          QStringLiteral("logs-*"),
          QObject::tr("Username / API Key ID"),
          QStringLiteral("elastic"),
          QObject::tr("Password / API Key"),
          QStringLiteral("elastic_password"),
          QObject::tr("Kibana / OpenSearch Dashboards URL"),
          QStringLiteral("https://kibana.internal:5601"),
          {
              {QStringLiteral("API Key"), QString(),
               CustomFieldKind::Concealed},
              {QStringLiteral("CA Fingerprint"), QString(),
               CustomFieldKind::Text},
              {QStringLiteral("Use HTTPS"), QStringLiteral("true"),
               CustomFieldKind::Boolean},
          },
      },
      {
          QStringLiteral("minio"),
          QStringLiteral("MinIO / S3"),
          9000,
          QObject::tr("S3 API Endpoint"),
          QStringLiteral("s3.internal.net"),
          QObject::tr("API Port"),
          QStringLiteral("9000"),
          QObject::tr("Default Bucket"),
          QStringLiteral("assets-prod"),
          QObject::tr("Access Key"),
          QStringLiteral("minioadmin"),
          QObject::tr("Secret Key"),
          QStringLiteral("minio_secret_key"),
          QObject::tr("MinIO Web Console URL"),
          QStringLiteral("https://minio-console.internal:9001"),
          {
              {QStringLiteral("Region"), QStringLiteral("us-east-1"),
               CustomFieldKind::Text},
              {QStringLiteral("Use HTTPS"), QStringLiteral("true"),
               CustomFieldKind::Boolean},
              {QStringLiteral("Host Alias"), QString(), CustomFieldKind::Text},
          },
      },
      {
          QStringLiteral("clickhouse"),
          QStringLiteral("ClickHouse"),
          8123,
          QObject::tr("ClickHouse Host"),
          QStringLiteral("ch.internal.net"),
          QObject::tr("HTTP / Native Port"),
          QStringLiteral("8123"),
          QObject::tr("Database Name"),
          QStringLiteral("analytics"),
          QObject::tr("Username"),
          QStringLiteral("default"),
          QObject::tr("Password"),
          QStringLiteral("ch_password"),
          QObject::tr("Web UI URL (Play / Tabix)"),
          QStringLiteral("https://ch-ui.internal"),
          {
              {QStringLiteral("Native Port"), QStringLiteral("9000"),
               CustomFieldKind::Text},
              {QStringLiteral("Host Alias"), QString(), CustomFieldKind::Text},
          },
      },
      {
          QStringLiteral("mssql"),
          QStringLiteral("SQL Server"),
          1433,
          QObject::tr("Server Host"),
          QStringLiteral("mssql.internal.net"),
          QObject::tr("Port"),
          QStringLiteral("1433"),
          QObject::tr("Database Name"),
          QStringLiteral("master"),
          QObject::tr("Login User"),
          QStringLiteral("sa"),
          QObject::tr("Password"),
          QStringLiteral("mssql_password"),
          QObject::tr("Web Admin URL"),
          QStringLiteral("https://sqladmin.internal"),
          {
              {QStringLiteral("Instance Name"), QString(),
               CustomFieldKind::Text},
              {QStringLiteral("Encrypt"), QStringLiteral("true"),
               CustomFieldKind::Boolean},
          },
      },
      {
          QStringLiteral("oracle"),
          QStringLiteral("Oracle Database"),
          1521,
          QObject::tr("Database Host"),
          QStringLiteral("oracle.internal.net"),
          QObject::tr("Listener Port"),
          QStringLiteral("1521"),
          QObject::tr("SID / Service Name"),
          QStringLiteral("ORCLPDB1"),
          QObject::tr("Username"),
          QStringLiteral("system"),
          QObject::tr("Password"),
          QStringLiteral("oracle_password"),
          QObject::tr("Enterprise Manager / APEX URL"),
          QStringLiteral("https://em.internal:5500/em"),
          {
              {QStringLiteral("Role (SYSDBA/Normal)"), QStringLiteral("Normal"),
               CustomFieldKind::Text},
              {QStringLiteral("Host Alias"), QString(), CustomFieldKind::Text},
          },
      },
      {
          QStringLiteral("sqlite"),
          QStringLiteral("SQLite"),
          0,
          QObject::tr("Host / Machine"),
          QStringLiteral("localhost"),
          QObject::tr("Port (Unused)"),
          QStringLiteral("0"),
          QObject::tr("Database File Path"),
          QStringLiteral("/var/data/app.sqlite3"),
          QObject::tr("User (Optional)"),
          QString(),
          QObject::tr("Encryption Key / PRAGMA Key"),
          QStringLiteral("sqlcipher_key"),
          QObject::tr("Web UI URL (Datasette / Adminer)"),
          QStringLiteral("https://datasette.internal"),
          {},
      },
      {
          QStringLiteral("custom"),
          QObject::tr("Generic / Custom"),
          5432,
          QObject::tr("Database Host"),
          QStringLiteral("db.internal.net"),
          QObject::tr("Database Port"),
          QStringLiteral("5432"),
          QObject::tr("Database Name"),
          QStringLiteral("production_db"),
          QObject::tr("Database User"),
          QStringLiteral("admin"),
          QObject::tr("Database Password"),
          QStringLiteral("db_password"),
          QObject::tr("Web Admin / Console URL"),
          QStringLiteral("https://admin.internal"),
          {
              {QStringLiteral("Host Alias"), QString(), CustomFieldKind::Text},
              {QStringLiteral("SSH Bastion"), QString(), CustomFieldKind::Text},
          },
      },
  };
  return specs;
}

inline const DatabaseEngineSpec &findDatabaseEngineSpec(const QString &dbType) {
  const QString normalized = dbType.trimmed().toLower();
  const auto &specs = databaseEngineSpecs();
  for (const auto &spec : specs) {
    if (spec.id == normalized) {
      return spec;
    }
  }
  return specs.last(); // "custom"
}

inline bool isKnownDefaultDatabasePort(int port) {
  if (port <= 0) {
    return true;
  }
  for (const auto &spec : databaseEngineSpecs()) {
    if (spec.defaultPort == port) {
      return true;
    }
  }
  return false;
}

inline QString inferDatabaseEngineId(int port, const QString &title) {
  const QString t = title.trimmed().toLower();
  if (t.contains(QStringLiteral("minio")) || t.contains(QStringLiteral("s3"))) {
    return QStringLiteral("minio");
  }
  if (t.contains(QStringLiteral("elastic")) ||
      t.contains(QStringLiteral("opensearch")) ||
      t.contains(QStringLiteral("kibana"))) {
    return QStringLiteral("elasticsearch");
  }
  if (t.contains(QStringLiteral("postgres")) ||
      t.contains(QStringLiteral("psql")) || t.contains(QStringLiteral("pg"))) {
    return QStringLiteral("postgresql");
  }
  if (t.contains(QStringLiteral("mariadb"))) {
    return QStringLiteral("mariadb");
  }
  if (t.contains(QStringLiteral("mysql"))) {
    return QStringLiteral("mysql");
  }
  if (t.contains(QStringLiteral("redis")) ||
      t.contains(QStringLiteral("valkey"))) {
    return QStringLiteral("redis");
  }
  if (t.contains(QStringLiteral("mongo"))) {
    return QStringLiteral("mongodb");
  }
  if (t.contains(QStringLiteral("clickhouse"))) {
    return QStringLiteral("clickhouse");
  }
  if (t.contains(QStringLiteral("mssql")) ||
      t.contains(QStringLiteral("sql server"))) {
    return QStringLiteral("mssql");
  }
  if (t.contains(QStringLiteral("oracle"))) {
    return QStringLiteral("oracle");
  }
  if (t.contains(QStringLiteral("sqlite"))) {
    return QStringLiteral("sqlite");
  }

  switch (port) {
  case 3306:
    return QStringLiteral("mysql");
  case 5432:
    return QStringLiteral("postgresql");
  case 6379:
    return QStringLiteral("redis");
  case 27017:
    return QStringLiteral("mongodb");
  case 9200:
    return QStringLiteral("elasticsearch");
  case 9000:
    return QStringLiteral("minio");
  case 8123:
    return QStringLiteral("clickhouse");
  case 1433:
    return QStringLiteral("mssql");
  case 1521:
    return QStringLiteral("oracle");
  default:
    return QStringLiteral("custom");
  }
}

inline QString buildDatabaseConnectionUri(const UiVaultItem &item,
                                          bool maskPassword) {
  const QString engine = item.dbType.trimmed().isEmpty()
                             ? inferDatabaseEngineId(item.dbPort, item.title)
                             : item.dbType.trimmed().toLower();
  const QString host = item.dbHost.trimmed();
  const QString db = item.dbName.trimmed();
  const QString user = item.username.trimmed();
  const QString pass =
      item.password.isEmpty()
          ? QString()
          : (maskPassword
                 ? QStringLiteral("••••••••")
                 : QString::fromUtf8(QUrl::toPercentEncoding(item.password)));
  const QString encodedUser =
      user.isEmpty() ? QString()
                     : QString::fromUtf8(QUrl::toPercentEncoding(user));

  if (engine == QStringLiteral("sqlite")) {
    return db.isEmpty() ? QString() : QStringLiteral("sqlite://%1").arg(db);
  }
  if (host.isEmpty()) {
    return QString();
  }

  const int effectivePort = item.dbPort > 0
                                ? item.dbPort
                                : findDatabaseEngineSpec(engine).defaultPort;
  QString scheme = engine;
  if (engine == QStringLiteral("mariadb")) {
    scheme = QStringLiteral("mysql");
  } else if (engine == QStringLiteral("minio") ||
             engine == QStringLiteral("elasticsearch")) {
    scheme =
        (effectivePort == 443 || effectivePort == 9200 || effectivePort == 9000)
            ? QStringLiteral("https")
            : QStringLiteral("http");
  } else if (engine == QStringLiteral("custom")) {
    scheme = QStringLiteral("db");
  }

  QString auth;
  if (!encodedUser.isEmpty() && !pass.isEmpty()) {
    auth = QStringLiteral("%1:%2@").arg(encodedUser, pass);
  } else if (!encodedUser.isEmpty()) {
    auth = QStringLiteral("%1@").arg(encodedUser);
  } else if (!pass.isEmpty() && engine == QStringLiteral("redis")) {
    auth = QStringLiteral(":%1@").arg(pass);
  }

  const QString hostPort =
      effectivePort > 0 ? QStringLiteral("%1:%2").arg(host).arg(effectivePort)
                        : host;
  const QString path = db.isEmpty() ? QString() : QStringLiteral("/%1").arg(db);
  return QStringLiteral("%1://%2%3%4").arg(scheme, auth, hostPort, path);
}

inline QString buildDatabaseCliCommand(const UiVaultItem &item,
                                       bool maskPassword) {
  const QString engine = item.dbType.trimmed().isEmpty()
                             ? inferDatabaseEngineId(item.dbPort, item.title)
                             : item.dbType.trimmed().toLower();
  const QString host = item.dbHost.trimmed();
  const QString db = item.dbName.trimmed();
  const QString user = item.username.trimmed();
  const QString pass =
      item.password.isEmpty()
          ? QString()
          : (maskPassword ? QStringLiteral("••••••••") : item.password);
  const int port = item.dbPort > 0 ? item.dbPort
                                   : findDatabaseEngineSpec(engine).defaultPort;

  if (engine == QStringLiteral("sqlite")) {
    return db.isEmpty() ? QString() : QStringLiteral("sqlite3 \"%1\"").arg(db);
  }
  if (host.isEmpty()) {
    return QString();
  }

  if (engine == QStringLiteral("postgresql")) {
    return QStringLiteral("psql \"%1\"")
        .arg(buildDatabaseConnectionUri(item, maskPassword));
  }
  if (engine == QStringLiteral("mysql") ||
      engine == QStringLiteral("mariadb")) {
    QString cmd = QStringLiteral("mysql -h %1 -P %2").arg(host).arg(port);
    if (!user.isEmpty()) {
      cmd += QStringLiteral(" -u %1").arg(user);
    }
    if (!pass.isEmpty()) {
      cmd += QStringLiteral(" -p'%1'").arg(pass);
    }
    if (!db.isEmpty()) {
      cmd += QStringLiteral(" %1").arg(db);
    }
    return cmd;
  }
  if (engine == QStringLiteral("redis")) {
    QString cmd = QStringLiteral("redis-cli -h %1 -p %2").arg(host).arg(port);
    if (!user.isEmpty()) {
      cmd += QStringLiteral(" --user %1").arg(user);
    }
    if (!pass.isEmpty()) {
      cmd += QStringLiteral(" -a '%1'").arg(pass);
    }
    if (!db.isEmpty() && db != QStringLiteral("0")) {
      cmd += QStringLiteral(" -n %1").arg(db);
    }
    return cmd;
  }
  if (engine == QStringLiteral("mongodb")) {
    return QStringLiteral("mongosh \"%1\"")
        .arg(buildDatabaseConnectionUri(item, maskPassword));
  }
  if (engine == QStringLiteral("clickhouse")) {
    QString cmd = QStringLiteral("clickhouse-client --host %1 --port %2")
                      .arg(host)
                      .arg(port);
    if (!user.isEmpty()) {
      cmd += QStringLiteral(" --user %1").arg(user);
    }
    if (!pass.isEmpty()) {
      cmd += QStringLiteral(" --password '%1'").arg(pass);
    }
    if (!db.isEmpty()) {
      cmd += QStringLiteral(" --database %1").arg(db);
    }
    return cmd;
  }
  if (engine == QStringLiteral("minio")) {
    const QString endpoint =
        host.startsWith(QStringLiteral("http"))
            ? host
            : QStringLiteral("https://%1:%2").arg(host).arg(port);
    return QStringLiteral("mc alias set svm-minio %1 %2 %3")
        .arg(endpoint, user.isEmpty() ? QStringLiteral("<access_key>") : user,
             pass.isEmpty() ? QStringLiteral("<secret_key>") : pass);
  }
  if (engine == QStringLiteral("elasticsearch")) {
    const QString endpoint =
        host.startsWith(QStringLiteral("http"))
            ? host
            : QStringLiteral("https://%1:%2").arg(host).arg(port);
    if (!user.isEmpty() && !pass.isEmpty()) {
      return QStringLiteral("curl -u %1:%2 %3").arg(user, pass, endpoint);
    }
    return QStringLiteral("curl %1").arg(endpoint);
  }
  if (engine == QStringLiteral("mssql")) {
    QString cmd = QStringLiteral("sqlcmd -S %1,%2").arg(host).arg(port);
    if (!user.isEmpty()) {
      cmd += QStringLiteral(" -U %1").arg(user);
    }
    if (!pass.isEmpty()) {
      cmd += QStringLiteral(" -P '%1'").arg(pass);
    }
    if (!db.isEmpty()) {
      cmd += QStringLiteral(" -d %1").arg(db);
    }
    return cmd;
  }
  if (engine == QStringLiteral("oracle")) {
    return QStringLiteral("sqlplus %1/%2@%3:%4/%5")
        .arg(user.isEmpty() ? QStringLiteral("user") : user,
             pass.isEmpty() ? QStringLiteral("password") : pass, host)
        .arg(port)
        .arg(db.isEmpty() ? QStringLiteral("ORCL") : db);
  }

  return buildDatabaseConnectionUri(item, maskPassword);
}

} // namespace svm::models
