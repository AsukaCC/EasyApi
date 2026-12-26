import { createRef, type ComponentRef } from 'react'
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { LiquidProviders } from '@/components/liquid'
import { useStepUp } from '@/composables/useStepUp'
import TotpLoginModal from '../TotpLoginModal'
import { totpErrorKey } from '@/utils/totpError'
import TotpStepUpDialog from '../TotpStepUpDialog'
import TotpDisableDialog from '@/components/user/profile/TotpDisableDialog'
import TotpSetupModal from '@/components/user/profile/TotpSetupModal'

const methods = vi.hoisted(() => ({
  getVerificationMethod: vi.fn(), stepUp: vi.fn(), initiateSetup: vi.fn(), enable: vi.fn(), disable: vi.fn(),
}))
const app = vi.hoisted(() => ({ showError: vi.fn(), showSuccess: vi.fn() }))
vi.mock('@/api', () => ({ totpAPI: methods }))
vi.mock('@/stores', () => ({ useAppStore: () => app }))
vi.mock('@/stores/app', () => ({ useAppStore: () => app }))
vi.mock('@/i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))

const randomDigits = () => Array.from(crypto.getRandomValues(new Uint8Array(6)), n => n % 10).join('')
const grouped = (digits: string) => ' \t' + digits.slice(0, 3) + '\u202f\u200b' + digits.slice(3) + '\n'
const paste = (field: HTMLElement, text: string) => fireEvent.paste(field, {
  clipboardData: { getData: (format: string) => format === 'text/plain' ? text : '' },
})
const mount = (body: React.ReactElement) => render(<LiquidProviders locale="en">{body}</LiquidProviders>)
const fill = (field: HTMLElement, value: string) => fireEvent.input(field, { target: { value } })
const button = (name: string) => screen.getByRole('button', { name }) as HTMLButtonElement

beforeEach(() => {
  vi.resetAllMocks()
  methods.getVerificationMethod.mockResolvedValue({ method: 'password' })
  methods.initiateSetup.mockImplementation(async () => ({ setup_token: crypto.randomUUID() }))
})
afterEach(cleanup)

it('keeps login verification open for partial input and accepts a complete paste', async () => {
  const verify = vi.fn()
  mount(<TotpLoginModal onVerify={verify} onCancel={vi.fn()} />)
  const fields = await screen.findAllByRole('textbox')
  expect(fields).toHaveLength(6)
  fill(fields[0], '1')
  expect(verify).not.toHaveBeenCalled()
  const digits = randomDigits()
  fireEvent.paste(fields[1], { clipboardData: { getData: (format: string) => format === 'text' ? digits : '' } })
  await waitFor(() => expect(verify).toHaveBeenCalledTimes(1))
  expect(verify.mock.calls[0][0] === digits).toBe(true)
})

it('replaces partial input with a grouped plain-text clipboard code without losing a leading zero', async () => {
  const verify = vi.fn()
  mount(<TotpLoginModal onVerify={verify} onCancel={vi.fn()} />)
  const fields = await screen.findAllByRole('textbox')
  const digits = '0' + randomDigits().slice(1)
  fill(fields[0], '9')
  paste(fields[2], grouped(digits))
  await waitFor(() => expect(verify).toHaveBeenCalledTimes(1))
  expect(verify.mock.calls[0][0] === digits).toBe(true)
  expect(fields.every((field, i) => (field as HTMLInputElement).value === digits[i])).toBe(true)
})

it('accepts a full code inserted into a single cell without a clipboard event', async () => {
  const verify = vi.fn()
  mount(<TotpLoginModal onVerify={verify} onCancel={vi.fn()} />)
  const fields = await screen.findAllByRole('textbox')
  const digits = randomDigits()
  expect(fields.every(field => !field.hasAttribute('maxlength'))).toBe(true)
  fill(fields[0], '9')
  fill(fields[1], grouped(digits))
  await waitFor(() => expect(verify).toHaveBeenCalledTimes(1))
  expect(verify.mock.calls[0][0] === digits).toBe(true)
  expect(fields.every((field, i) => (field as HTMLInputElement).value === digits[i])).toBe(true)
})

it('lets a browser insert text when clipboard data is unavailable and normalizes full-width digits', async () => {
  const verify = vi.fn()
  mount(<TotpLoginModal onVerify={verify} onCancel={vi.fn()} />)
  const fields = await screen.findAllByRole('textbox')
  const digits = randomDigits()
  const text = grouped(digits).replace(/[0-9]/g, digit => String.fromCharCode(digit.charCodeAt(0) + 0xfee0))
  fill(fields[0], '9')
  expect(fireEvent.paste(fields[0], { clipboardData: { getData: () => '' } })).toBe(true)
  fireEvent.input(fields[0], { data: text, inputType: 'insertText', target: { value: '9' + text } })
  await waitFor(() => expect(verify).toHaveBeenCalledTimes(1))
  expect(verify.mock.calls[0][0] === digits).toBe(true)
})

it('does not combine partial paste with old digits or silently truncate a longer code', async () => {
  const verify = vi.fn()
  mount(<TotpLoginModal onVerify={verify} onCancel={vi.fn()} />)
  const fields = await screen.findAllByRole('textbox')
  const digits = randomDigits()
  fill(fields[5], '8')
  paste(fields[0], digits.slice(0, 5))
  expect((fields[5] as HTMLInputElement).value === '').toBe(true)
  paste(fields[0], digits + '7')
  await Promise.resolve()
  expect(verify).not.toHaveBeenCalled()
  fill(fields[5], digits[5])
  await waitFor(() => expect(verify).toHaveBeenCalledTimes(1))
  expect(verify.mock.calls[0][0] === digits).toBe(true)
})

it('does not finish an administrative verification after a failed code', async () => {
  const controller = useStepUp()
  controller.visible.value = true
  const verified = vi.spyOn(controller, 'onVerified')
  methods.stepUp.mockRejectedValueOnce(new Error('verification failed'))
  mount(<TotpStepUpDialog controller={controller} />)
  const fields = await screen.findAllByRole('textbox')
  const autofill = document.querySelector<HTMLInputElement>('[autocomplete="one-time-code"]')!
  expect(autofill.hasAttribute('maxlength')).toBe(false)
  const digits = randomDigits()
  fill(autofill, grouped(digits))
  await waitFor(() => expect(app.showError).toHaveBeenCalledOnce())
  expect(methods.stepUp.mock.calls[0][0] === digits).toBe(true)
  expect(autofill.value === '').toBe(true)
  expect(verified).not.toHaveBeenCalled()
  expect(fields.every(field => !(field as HTMLInputElement).value)).toBe(true)
  expect(controller.visible.value).toBe(true)
  expect(document.activeElement === fields[0]).toBe(true)
  randomDigits().split('').forEach((digit, index) => fill(fields[index], digit))
  await waitFor(() => expect(verified).toHaveBeenCalledOnce())
  expect(controller.visible.value).toBe(false)
})

it('waits for verification before showing setup and requires six digits to enable', async () => {
  const success = vi.fn()
  mount(<TotpSetupModal onSuccess={success} onClose={vi.fn()} />)
  const password = await screen.findByLabelText('profile.currentPassword')
  expect(button('common.next').disabled).toBe(true)
  fill(password, crypto.randomUUID())
  fireEvent.click(button('common.next'))
  await screen.findByText('profile.totp.manualEntry')
  expect(methods.initiateSetup).toHaveBeenCalledOnce()
  fireEvent.click(button('common.next'))
  const fields = await screen.findAllByRole('textbox')
  expect(button('profile.totp.verify').disabled).toBe(true)
  const digits = randomDigits()
  paste(fields[3], grouped(digits))
  expect(methods.enable).not.toHaveBeenCalled()
  expect(button('profile.totp.verify').disabled).toBe(false)
  fireEvent.click(button('profile.totp.verify'))
  await waitFor(() => expect(success).toHaveBeenCalledOnce())
  expect(methods.enable).toHaveBeenCalledOnce()
  expect(methods.enable.mock.calls[0][0].totp_code === digits).toBe(true)
})

it('keeps the challenge open after a spent code and localizes invalid and expired checks', async () => {
  const ref = createRef<ComponentRef<typeof TotpLoginModal>>()
  const cancel = vi.fn()
  const verify = vi.fn()
  mount(<TotpLoginModal ref={ref} onVerify={verify} onCancel={cancel} />)
  const fields = await screen.findAllByRole('textbox')
  paste(fields[0], grouped(randomDigits()))
  await waitFor(() => expect(verify).toHaveBeenCalledOnce())
  act(() => ref.current!.setError({ reason: 'TOTP_CODE_ALREADY_USED' }))
  await screen.findByText('auth.totp.codeUsed')
  expect(cancel).not.toHaveBeenCalled()
  expect(app.showError).not.toHaveBeenCalled()
  expect(fields.every(field => !(field as HTMLInputElement).value)).toBe(true)
  paste(fields[0], grouped(randomDigits()))
  await waitFor(() => expect(verify).toHaveBeenCalledTimes(2))
  act(() => ref.current!.setError({ code: 400, reason: 'TOTP_INVALID_CODE', message: 'invalid totp code' }))
  expect(app.showError).toHaveBeenLastCalledWith('auth.totp.verifyFailed')
  expect(cancel).not.toHaveBeenCalled()
  act(() => ref.current!.setError({ reason: 'TOTP_LOGIN_EXPIRED' }))
  expect(app.showError).toHaveBeenLastCalledWith('auth.totp.loginExpired')
  expect(cancel).toHaveBeenCalledOnce()
})

it('localizes nested, rate-limited and unexpected errors without showing server text', () => {
  expect(totpErrorKey({ response: { data: { code: 400, reason: 'TOTP_SETUP_EXPIRED' } } }))
    .toBe('profile.totp.setupExpired')
  expect(totpErrorKey({ reason: 'TOTP_TOO_MANY_ATTEMPTS' })).toBe('auth.totp.tooManyAttempts')
  expect(totpErrorKey({ status: 429 })).toBe('auth.totp.tooManyAttempts')
  expect(totpErrorKey(new Error('Unknown response'))).toBe('auth.totp.loginFailed')
})

it('requires password and a complete, unused authenticator code even when setup uses email', async () => {
  methods.getVerificationMethod.mockResolvedValue({ method: 'email' })
  const success = vi.fn()
  mount(<TotpDisableDialog onSuccess={success} onClose={vi.fn()} />)
  const pass = await screen.findByLabelText('profile.currentPassword')
  const fields = await screen.findAllByRole('textbox')
  const confirm = button('profile.totp.confirmDisable')
  expect(fields).toHaveLength(6)
  expect(methods.getVerificationMethod).not.toHaveBeenCalled()
  expect(screen.queryByLabelText('profile.totp.emailCode')).toBeNull()
  const digits = '0' + randomDigits().slice(1)
  paste(fields[0], grouped(digits))
  expect(confirm.disabled).toBe(true)
  paste(fields[1], digits.slice(0, 5))
  const password = ' ' + crypto.randomUUID() + ' '
  fill(pass, password)
  expect(confirm.disabled).toBe(true)
  fireEvent.submit(pass.closest('form')!)
  expect(methods.disable).not.toHaveBeenCalled()
  paste(fields[3], grouped(digits))
  expect(confirm.disabled).toBe(false)
  expect(methods.disable).not.toHaveBeenCalled()
  fireEvent.click(confirm)
  await waitFor(() => expect(success).toHaveBeenCalledOnce())
  expect(methods.disable).toHaveBeenCalledOnce()
  const [body] = methods.disable.mock.calls[0]
  expect(body.password === password && body.totp_code === digits).toBe(true)
  expect(Object.keys(body).sort()).toEqual(['password', 'totp_code'])
})

it('keeps the disable dialog open for a new code or a corrected password', async () => {
  methods.disable.mockRejectedValueOnce({ reason: 'TOTP_CODE_ALREADY_USED' })
    .mockRejectedValueOnce({ reason: 'PASSWORD_INCORRECT' })
    .mockResolvedValueOnce({ success: true })
  const success = vi.fn()
  const close = vi.fn()
  mount(<TotpDisableDialog onSuccess={success} onClose={close} />)
  const pass = await screen.findByLabelText('profile.currentPassword') as HTMLInputElement
  const fields = await screen.findAllByRole('textbox')
  const confirm = button('profile.totp.confirmDisable')
  fill(pass, crypto.randomUUID())
  paste(fields[0], randomDigits())
  fireEvent.click(confirm)
  await screen.findByText('auth.totp.codeUsed')
  expect(confirm.disabled).toBe(true)
  expect(fields.every(field => !(field as HTMLInputElement).value)).toBe(true)
  expect(Boolean(pass.value)).toBe(true)
  paste(fields[0], randomDigits())
  fireEvent.click(confirm)
  await screen.findByText('profile.totp.passwordIncorrect')
  expect(confirm.disabled).toBe(true)
  expect(Boolean(pass.value)).toBe(false)
  expect(close).not.toHaveBeenCalled()
  expect(success).not.toHaveBeenCalled()
  fill(pass, crypto.randomUUID())
  paste(fields[0], randomDigits())
  fireEvent.click(confirm)
  await waitFor(() => expect(success).toHaveBeenCalledOnce())
})
