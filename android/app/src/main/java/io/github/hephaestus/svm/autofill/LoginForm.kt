package io.github.hephaestus.svm.autofill

/** What Android tells about one field of a page or app. */
data class FormField<Id>(
    val id: Id,
    /** The web page it is on, such as `https://example.com`, also inside a frame. */
    val origin: String?,
    val hints: List<String> = emptyList(),
    /** `type`, `name`, `id` and `autocomplete` of a web field. */
    val html: Map<String, String> = emptyMap(),
    /** The name in the app's code, such as `edit_username`. */
    val name: String = "",
    val isPassword: Boolean = false,
    val isEmail: Boolean = false,
    val isText: Boolean = true,
    val isFocused: Boolean = false,
    val value: String = "",
)

/** The fields that take a login. */
data class LoginForm<Id>(val origin: String?, val username: FormField<Id>?, val password: FormField<Id>?)

private enum class Role { Username, Password, Other }

private val NOT_LOGIN = listOf("search", "coupon", "captcha", "comment", "one-time-code", "otp")
private val USERNAME = listOf("user", "email", "login", "account", "identifier")

private fun <Id> roleOf(field: FormField<Id>): Role {
    val autocomplete = field.html["autocomplete"].orEmpty().lowercase()
    val type = field.html["type"].orEmpty().lowercase()
    val hints = field.hints.map(String::lowercase)
    val names = listOf(field.name, field.html["name"].orEmpty(), field.html["id"].orEmpty()).map(String::lowercase)
    return when {
        // A new password is for the user to make up, not for an old one to be filled in.
        "new-password" in autocomplete || hints.any { it == "newpassword" } -> Role.Other
        NOT_LOGIN.any { word -> word in autocomplete || type == word || names.any { word in it } } -> Role.Other
        hints.any { "password" in it } || type == "password" || "current-password" in autocomplete || field.isPassword -> Role.Password
        !field.isText || type in listOf("checkbox", "radio", "submit", "button", "hidden") -> Role.Other
        hints.any { "username" in it || "email" in it } || "username" in autocomplete || "email" in autocomplete -> Role.Username
        type == "email" || field.isEmail || names.any { name -> USERNAME.any { it in name } } -> Role.Username
        else -> Role.Other
    }
}

/**
 * Finds the login around the focused field; `null` when there is none.
 *
 * Only fields of the same page count: a page must not collect the login of a frame it
 * embeds, nor the other way round.
 */
fun <Id> findLogin(all: List<FormField<Id>>): LoginForm<Id>? {
    val focused = all.firstOrNull { it.isFocused }
    val origin = if (focused != null) focused.origin else all.firstNotNullOfOrNull { it.origin }
    val fields = all.filter { it.origin == origin }
    val roles = fields.map(::roleOf)
    val passwordAt = fields.indices.firstOrNull { roles[it] == Role.Password && fields[it].isFocused }
        ?: roles.indexOf(Role.Password).takeIf { it >= 0 }
    val usernameAt = fields.indices.firstOrNull { roles[it] == Role.Username && fields[it].isFocused }
        ?: fields.indices.lastOrNull { roles[it] == Role.Username && (passwordAt == null || it < passwordAt) }
        // An unnamed text field right before the password.
        ?: passwordAt?.let { at -> (at - 1).takeIf { it >= 0 && fields[it].isText && fields[it].html["type"] in listOf(null, "", "text") } }
    if (passwordAt == null && usernameAt == null) return null
    return LoginForm(origin, usernameAt?.let(fields::get), passwordAt?.let(fields::get))
}
