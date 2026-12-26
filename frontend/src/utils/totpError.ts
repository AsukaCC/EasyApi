import { extractApiErrorCode } from './apiError'

// Never show an untranslated authentication response or its request data.
export function totpErrorKey(error: unknown, fallback = 'auth.totp.loginFailed'): string {
  const status = error && typeof error === 'object' && 'status' in error ? error.status : undefined
  if (status === 429) return 'auth.totp.tooManyAttempts'
  switch (extractApiErrorCode(error)) {
    case 'TOTP_CODE_ALREADY_USED': return 'auth.totp.codeUsed'
    case 'TOTP_INVALID_CODE': return 'auth.totp.verifyFailed'
    case 'TOTP_LOGIN_EXPIRED': return 'auth.totp.loginExpired'
    case 'TOTP_SETUP_EXPIRED': return 'profile.totp.setupExpired'
    case 'PASSWORD_REQUIRED':
    case 'PASSWORD_INCORRECT': return 'profile.totp.passwordIncorrect'
    case 'INVALID_VERIFY_CODE': return 'profile.totp.emailCodeInvalid'
    case 'TOTP_TOO_MANY_ATTEMPTS':
    case 'VERIFY_CODE_MAX_ATTEMPTS':
    case '429': return 'auth.totp.tooManyAttempts'
    default: return fallback
  }
}
