const utf8 = new TextEncoder()

// Keep these categories in sync with src/auth/password.rs. Do not trim or
// normalize a password: a user's spaces count towards its length, not a class.
export function passwordIssue(value: string) {
  if (utf8.encode(value).byteLength > 72) return 'auth.passwordTooLong'
  if (Array.from(value).length < 8) return 'auth.passwordTooShort'
  const classes = [/\p{L}/u, /\p{N}/u, /[\p{P}\p{S}]/u]
  if (classes.filter(pattern => pattern.test(value)).length < 2) return 'auth.passwordNeedsMix'
  return null
}

export function generatePassword(): string {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_'
  const bytes = new Uint8Array(16)
  let value: string
  do {
    crypto.getRandomValues(bytes)
    value = Array.from(bytes, byte => alphabet[byte & 63]).join('')
  } while (passwordIssue(value))
  return value
}
