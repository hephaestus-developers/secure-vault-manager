package io.github.hephaestus.svm

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import org.json.JSONArray
import org.json.JSONObject

enum class FieldKind { Text, Secret, SecretNumber, SecretLines, Lines, Number, Phone, Email, Url, Totp }

/** A field of an item, by its place in the JSON (`docs/10`), such as `cardDetails.pin`. */
data class Field(
    val path: String,
    @param:StringRes val label: Int,
    val kind: FieldKind = FieldKind.Text,
    val choices: List<String> = emptyList(),
) {
    val isSecret
        get() = kind == FieldKind.Secret || kind == FieldKind.SecretNumber || kind == FieldKind.SecretLines
}

/** The kinds of items, with the fields each one shows. Notes and own fields come after. */
enum class ItemType(
    val id: String,
    @param:StringRes val label: Int,
    @param:DrawableRes val icon: Int,
    /** Index into the category colours. */
    val color: Int,
    val fields: List<Field>,
    /** The fields a form starts with when there are many; empty for all of them. */
    private val basics: Set<String> = emptySet(),
) {
    Login(
        "login", R.string.type_login, R.drawable.ic_login, 0,
        listOf(
            Field("username", R.string.username),
            Field("password", R.string.password, FieldKind.Secret),
            Field("websiteUrl", R.string.website, FieldKind.Url),
            Field("totpSecret", R.string.one_time_password, FieldKind.Totp),
        ),
    ),
    Card(
        "card", R.string.type_card, R.drawable.ic_card, 4,
        listOf(
            Field("username", R.string.cardholder),
            Field("cardNumber", R.string.card_number, FieldKind.SecretNumber),
            Field("cardExpiry", R.string.card_expiry),
            Field("cardCvv", R.string.card_cvv, FieldKind.SecretNumber),
            Field("cardDetails.pin", R.string.pin, FieldKind.SecretNumber),
            Field("cardDetails.cardType", R.string.card_type),
            Field("cardDetails.validFrom", R.string.valid_from),
            Field("cardDetails.issuingBank", R.string.issuing_bank),
            Field("cardDetails.phoneLocal", R.string.phone_local, FieldKind.Phone),
            Field("cardDetails.phoneTollFree", R.string.phone_toll_free, FieldKind.Phone),
            Field("cardDetails.phoneIntl", R.string.phone_international, FieldKind.Phone),
            Field("cardDetails.creditLimit", R.string.credit_limit),
            Field("cardDetails.cashWithdrawalLimit", R.string.cash_limit),
            Field("websiteUrl", R.string.website, FieldKind.Url),
        ),
        setOf("username", "cardNumber", "cardExpiry", "cardCvv", "cardDetails.pin", "cardDetails.cardType", "cardDetails.issuingBank"),
    ),
    Identity(
        "identity", R.string.type_identity, R.drawable.ic_identity, 2,
        listOf(
            Field("username", R.string.full_name),
            Field("cardNumber", R.string.document_number, FieldKind.Secret),
            Field("identityDetails.firstName", R.string.first_name),
            Field("identityDetails.initial", R.string.initial),
            Field("identityDetails.lastName", R.string.last_name),
            Field("identityDetails.gender", R.string.gender),
            Field("identityDetails.birthDate", R.string.birth_date),
            Field("identityDetails.occupation", R.string.occupation),
            Field("identityDetails.company", R.string.company),
            Field("identityDetails.department", R.string.department),
            Field("identityDetails.jobTitle", R.string.job_title),
            Field("identityDetails.street", R.string.street),
            Field("identityDetails.district", R.string.district),
            Field("identityDetails.city", R.string.city),
            Field("identityDetails.state", R.string.state),
            Field("identityDetails.postalCode", R.string.postal_code),
            Field("identityDetails.country", R.string.country),
            Field("identityDetails.phoneDefault", R.string.phone, FieldKind.Phone),
            Field("identityDetails.phoneHome", R.string.phone_home, FieldKind.Phone),
            Field("identityDetails.phoneCell", R.string.phone_cell, FieldKind.Phone),
            Field("identityDetails.phoneBusiness", R.string.phone_business, FieldKind.Phone),
            Field("identityDetails.email", R.string.email, FieldKind.Email),
            Field("identityDetails.internetUsername", R.string.username),
            Field("websiteUrl", R.string.website, FieldKind.Url),
        ),
        setOf(
            "username", "cardNumber", "identityDetails.birthDate", "identityDetails.street",
            "identityDetails.city", "identityDetails.phoneDefault", "identityDetails.email",
        ),
    ),
    Note("secure_note", R.string.type_note, R.drawable.ic_note, 1, emptyList()),
    BankAccount(
        "bank_account", R.string.type_bank, R.drawable.ic_bank, 4,
        listOf(
            Field("bankAccountDetails.bankName", R.string.bank_name),
            Field("username", R.string.account_holder),
            Field("bankAccountDetails.accountType", R.string.account_type),
            Field("bankAccountDetails.accountNumber", R.string.account_number, FieldKind.SecretNumber),
            Field("bankAccountDetails.iban", R.string.iban, FieldKind.Secret),
            Field("bankAccountDetails.swift", R.string.swift),
            Field("bankAccountDetails.routingNumber", R.string.routing_number, FieldKind.Number),
            Field("bankAccountDetails.pin", R.string.pin, FieldKind.SecretNumber),
            Field("bankAccountDetails.branchName", R.string.branch_name),
            Field("bankAccountDetails.branchPhone", R.string.branch_phone, FieldKind.Phone),
            Field("bankAccountDetails.branchAddress", R.string.branch_address),
            Field("websiteUrl", R.string.website, FieldKind.Url),
        ),
    ),
    CryptoWallet(
        "crypto_wallet", R.string.type_wallet, R.drawable.ic_wallet, 5,
        listOf(
            Field("cryptoWalletDetails.walletApp", R.string.wallet_app),
            Field("cryptoWalletDetails.walletType", R.string.wallet_type),
            Field("cryptoWalletDetails.recoveryPhrase", R.string.recovery_phrase, FieldKind.SecretLines),
            Field("cryptoWalletDetails.passphrase", R.string.passphrase, FieldKind.Secret),
            Field("cryptoWalletDetails.pin", R.string.pin, FieldKind.SecretNumber),
            Field("password", R.string.password, FieldKind.Secret),
            Field("cryptoWalletDetails.network", R.string.network),
            Field("cryptoWalletDetails.address", R.string.wallet_address),
            Field("cryptoWalletDetails.privateKey", R.string.private_key, FieldKind.Secret),
            Field("cryptoWalletDetails.derivationPath", R.string.derivation_path),
            Field("websiteUrl", R.string.website, FieldKind.Url),
        ),
    ),
    Wifi(
        "wifi", R.string.type_wifi, R.drawable.ic_wifi, 1,
        listOf(
            Field("wifiSsid", R.string.wifi_name),
            Field("password", R.string.password, FieldKind.Secret),
            Field(
                "wifiSecurity", R.string.wifi_security,
                choices = listOf(
                    "WPA2/WPA3", "WPA2 Personal", "WPA3 Personal", "WPA2 Enterprise",
                    "WPA3 Enterprise", "WPA", "WEP", "No Security",
                ),
            ),
            Field("wifiDetails.baseStationName", R.string.router_name),
            Field("wifiDetails.baseStationPassword", R.string.router_password, FieldKind.Secret),
            Field("wifiDetails.serverAddress", R.string.server_address),
            Field("wifiDetails.airportId", R.string.airport_id),
            Field("wifiDetails.attachedStoragePassword", R.string.storage_password, FieldKind.Secret),
        ),
    ),
    SshKey(
        "ssh_key", R.string.type_ssh, R.drawable.ic_ssh, 3,
        listOf(
            Field("sshPrivateKey", R.string.private_key, FieldKind.SecretLines),
            Field("password", R.string.passphrase, FieldKind.Secret),
            Field("sshPublicKey", R.string.public_key, FieldKind.Lines),
            Field("sshFingerprint", R.string.fingerprint),
        ),
    ),
    Server(
        "server", R.string.type_server, R.drawable.ic_server, 3,
        listOf(
            Field("websiteUrl", R.string.server_address),
            Field("username", R.string.username),
            Field("password", R.string.password, FieldKind.Secret),
            Field("serverDetails.consoleUrl", R.string.console_url, FieldKind.Url),
            Field("serverDetails.consoleUsername", R.string.console_username),
            Field("serverDetails.consolePassword", R.string.console_password, FieldKind.Secret),
            Field("serverDetails.providerName", R.string.provider),
            Field("serverDetails.providerWebsite", R.string.provider_website, FieldKind.Url),
            Field("serverDetails.supportUrl", R.string.support_url, FieldKind.Url),
            Field("serverDetails.supportPhone", R.string.support_phone, FieldKind.Phone),
        ),
    ),
    Database(
        "database", R.string.type_database, R.drawable.ic_database, 5,
        listOf(
            Field(
                "dbType", R.string.database_type,
                choices = listOf("PostgreSQL", "MySQL", "MariaDB", "SQLite", "MongoDB", "Redis"),
            ),
            Field("dbHost", R.string.host),
            Field("dbPort", R.string.port, FieldKind.Number),
            Field("dbName", R.string.database_name),
            Field("username", R.string.username),
            Field("password", R.string.password, FieldKind.Secret),
            Field("websiteUrl", R.string.website, FieldKind.Url),
        ),
    ),
    Environment("environment", R.string.type_environment, R.drawable.ic_environment, 2, emptyList());

    fun isBasic(field: Field) = basics.isEmpty() || field.path in basics

    companion object {
        fun of(id: String) = entries.firstOrNull { it.id == id } ?: Login
    }
}

/** A field the user added. `kind` is `text`, `concealed`, `boolean` or `date`. */
data class OwnField(val id: String, val label: String, val value: String, val kind: String, val json: JSONObject)

/**
 * An item as the JSON of the vault. What this app does not know stays as it is, so that
 * saving here loses nothing that another device wrote.
 */
class ItemDocument(text: String) {
    private val json = JSONObject(text)

    val id: String get() = json.optString("id")
    val type get() = ItemType.of(json.optString("category"))
    val isFavorite get() = json.optBoolean("isFavorite")
    val isArchived get() = json.optBoolean("isArchived")
    val isTrashed get() = json.optBoolean("isDeleted")
    val updatedAt get() = json.optLong("updatedAt")

    operator fun get(path: String): String {
        val (parent, key) = locate(path, create = false) ?: return ""
        return when (val value = parent.opt(key)) {
            null, JSONObject.NULL -> ""
            // An unset port.
            is Number -> value.toLong().takeIf { it != 0L }?.toString().orEmpty()
            else -> value.toString()
        }
    }

    operator fun set(path: String, value: String) {
        if (get(path) == value) return
        val (parent, key) = locate(path, create = true)!!
        parent.put(key, if (path == "dbPort") value.toIntOrNull() ?: 0 else value)
    }

    operator fun set(path: String, value: Boolean) {
        json.put(path, value)
    }

    /** Websites besides the first one. */
    val moreWebsites: List<String>
        get() = objects("additionalWebsites").map { it.optString("url") }

    /** Sites whose passkeys the item holds. */
    val passkeySites: List<String>
        get() = objects("passkeys").map { it.optString("rpId") }

    var ownFields: List<OwnField>
        get() = objects("customFields").map {
            OwnField(it.optString("id"), it.optString("label"), it.optString("value"), it.optString("kind", "text"), it)
        }
        set(fields) {
            val array = JSONArray()
            for (field in fields) {
                array.put(
                    JSONObject(field.json.toString())
                        .put("id", field.id)
                        .put("label", field.label)
                        .put("value", field.value)
                        .put("kind", field.kind),
                )
            }
            json.put("customFields", array)
        }

    override fun toString() = json.toString()

    private fun objects(key: String): List<JSONObject> {
        val array = json.optJSONArray(key) ?: return emptyList()
        return (0 until array.length()).mapNotNull(array::optJSONObject)
    }

    private fun locate(path: String, create: Boolean): Pair<JSONObject, String>? {
        val group = path.substringBefore('.', "")
        if (group.isEmpty()) return json to path
        val inner = json.optJSONObject(group)
            ?: if (create) JSONObject().also { json.put(group, it) } else return null
        return inner to path.substringAfter('.')
    }

    companion object {
        fun new(type: ItemType, vaultId: String) =
            ItemDocument(JSONObject().put("category", type.id).put("vaultId", vaultId).toString())
    }
}
