import { LiquidButton } from '@/components/liquid'
import { ref, reactive, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { TLSFingerprintProfile } from '@/api/admin/tlsFingerprintProfile'
import BaseDialog from '@/components/common/BaseDialog'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view('TLSFingerprintProfilesModal', ['show'], ['onClose'], ['show'], (ctx) => {
  const props = ctx.inputs<{
    show: boolean
  }>()

  const emit = ctx.events<{
    close: []
  }>()

  // eslint-disable-next-line @typescript-eslint/no-unused-vars
  void emit // suppress unused warning - emit is used via $emit in template

  const { t } = useI18n()
  const appStore = useAppStore()

  const profiles = ref<TLSFingerprintProfile[]>([])
  const loading = ref(false)
  const submitting = ref(false)
  const showCreateModal = ref(false)
  const showEditModal = ref(false)
  const showDeleteDialog = ref(false)
  const editingProfile = ref<TLSFingerprintProfile | null>(null)
  const deletingProfile = ref<TLSFingerprintProfile | null>(null)
  const yamlInput = ref('')

  // Raw string inputs for array fields
  const fieldInputs = reactive({
    cipher_suites: '',
    curves: '',
    point_formats: '',
    signature_algorithms: '',
    alpn_protocols: '',
    supported_versions: '',
    key_share_groups: '',
    psk_modes: '',
    extensions: '',
  })

  const form = reactive({
    name: '',
    description: null as string | null,
    enable_grease: false,
  })

  // Load profiles when dialog opens
  watch(
    () => props.show,
    (newVal) => {
      if (newVal) {
        loadProfiles()
      }
    },
  )

  const loadProfiles = async () => {
    loading.value = true
    try {
      profiles.value = await adminAPI.tlsFingerprintProfiles.list()
    } catch (error) {
      appStore.showError(t('admin.tlsFingerprintProfiles.loadFailed'))
      console.error('Error loading TLS fingerprint profiles:', error)
    } finally {
      loading.value = false
    }
  }

  const resetForm = () => {
    form.name = ''
    form.description = null
    form.enable_grease = false
    fieldInputs.cipher_suites = ''
    fieldInputs.curves = ''
    fieldInputs.point_formats = ''
    fieldInputs.signature_algorithms = ''
    fieldInputs.alpn_protocols = ''
    fieldInputs.supported_versions = ''
    fieldInputs.key_share_groups = ''
    fieldInputs.psk_modes = ''
    fieldInputs.extensions = ''
    yamlInput.value = ''
  }

  /**
   * Parse YAML output from tls-fingerprint-web and fill form fields.
   * Expected format:
   *   # comment lines
   *   profile_key:
   *     name: "Profile Name"
   *     enable_grease: false
   *     cipher_suites: [4866, 4867, ...]
   *     alpn_protocols: ["h2", "http/1.1"]
   *     ...
   */
  const parseYamlInput = () => {
    const text = yamlInput.value.trim()
    if (!text) return

    // Simple YAML parser for flat key-value structure
    // Extracts "key: value" lines, handling arrays like [1, 2, 3] and ["h2", "http/1.1"]
    const lines = text.split('\n')

    let foundName = false

    for (const line of lines) {
      const trimmed = line.trim()
      // Skip comments and empty lines
      if (!trimmed || trimmed.startsWith('#')) continue

      // Match "key: value" pattern (must have at least 2 leading spaces to be a property)
      const match = trimmed.match(/^(\w+):\s*(.+)$/)
      if (!match) continue

      const [, key, rawValue] = match
      const value = rawValue.trim()

      switch (key) {
        case 'name': {
          // Remove surrounding quotes
          const unquoted = value.replace(/^["']|["']$/g, '')
          if (unquoted) {
            form.name = unquoted
            foundName = true
          }
          break
        }
        case 'enable_grease':
          form.enable_grease = value === 'true'
          break
        case 'cipher_suites':
        case 'curves':
        case 'point_formats':
        case 'signature_algorithms':
        case 'supported_versions':
        case 'key_share_groups':
        case 'psk_modes':
        case 'extensions': {
          // Parse YAML array: [1, 2, 3] — values are decimal integers from tls-fingerprint-web
          const arrMatch = value.match(/^\[(.*)?\]$/)
          if (arrMatch) {
            const inner = arrMatch[1] || ''
            fieldInputs[key as keyof typeof fieldInputs] = inner
              .split(',')
              .map((s) => s.trim())
              .filter((s) => s.length > 0)
              .join(', ')
          }
          break
        }
        case 'alpn_protocols': {
          // Parse string array: ["h2", "http/1.1"]
          const arrMatch = value.match(/^\[(.*)?\]$/)
          if (arrMatch) {
            const inner = arrMatch[1] || ''
            fieldInputs.alpn_protocols = inner
              .split(',')
              .map((s) => s.trim().replace(/^["']|["']$/g, ''))
              .filter((s) => s.length > 0)
              .join(', ')
          }
          break
        }
      }
    }

    if (foundName) {
      appStore.showSuccess(t('admin.tlsFingerprintProfiles.form.yamlParsed'))
    } else {
      appStore.showError(t('admin.tlsFingerprintProfiles.form.yamlParseFailed'))
    }
  }

  // Auto-parse on paste event
  const handleYamlPaste = () => {
    // Use nextTick to ensure v-model has updated
    setTimeout(() => parseYamlInput(), 50)
  }

  const closeFormModal = () => {
    showCreateModal.value = false
    showEditModal.value = false
    editingProfile.value = null
    resetForm()
  }

  // Parse a comma-separated string of numbers supporting both hex (0x...) and decimal
  const parseNumericArray = (input: string): number[] => {
    if (!input.trim()) return []
    return input
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0)
      .map((s) => (s.startsWith('0x') || s.startsWith('0X') ? parseInt(s, 16) : parseInt(s, 10)))
      .filter((n) => !isNaN(n))
  }

  // Parse a comma-separated string of string values
  const parseStringArray = (input: string): string[] => {
    if (!input.trim()) return []
    return input
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0)
  }

  // Format a number as hex with 0x prefix and 4-digit padding
  const formatHex = (n: number): string => '0x' + n.toString(16).padStart(4, '0')

  // Format numeric arrays for display in textarea (null-safe)
  const formatNumericArray = (arr: number[] | null | undefined): string =>
    (arr ?? []).map(formatHex).join(', ')

  // For point_formats and psk_modes (uint8), show as plain numbers (null-safe)
  const formatPlainNumericArray = (arr: number[] | null | undefined): string => (arr ?? []).join(', ')

  const handleEdit = (profile: TLSFingerprintProfile) => {
    editingProfile.value = profile
    form.name = profile.name
    form.description = profile.description
    form.enable_grease = profile.enable_grease
    fieldInputs.cipher_suites = formatNumericArray(profile.cipher_suites)
    fieldInputs.curves = formatPlainNumericArray(profile.curves)
    fieldInputs.point_formats = formatPlainNumericArray(profile.point_formats)
    fieldInputs.signature_algorithms = formatNumericArray(profile.signature_algorithms)
    fieldInputs.alpn_protocols = (profile.alpn_protocols ?? []).join(', ')
    fieldInputs.supported_versions = formatNumericArray(profile.supported_versions)
    fieldInputs.key_share_groups = formatPlainNumericArray(profile.key_share_groups)
    fieldInputs.psk_modes = formatPlainNumericArray(profile.psk_modes)
    fieldInputs.extensions = formatNumericArray(profile.extensions)
    showEditModal.value = true
  }

  const handleDelete = (profile: TLSFingerprintProfile) => {
    deletingProfile.value = profile
    showDeleteDialog.value = true
  }

  const handleSubmit = async () => {
    if (!form.name.trim()) {
      appStore.showError(t('admin.tlsFingerprintProfiles.form.name') + ' ' + t('common.required'))
      return
    }

    submitting.value = true
    try {
      const data = {
        name: form.name.trim(),
        description: form.description?.trim() || null,
        enable_grease: form.enable_grease,
        cipher_suites: parseNumericArray(fieldInputs.cipher_suites),
        curves: parseNumericArray(fieldInputs.curves),
        point_formats: parseNumericArray(fieldInputs.point_formats),
        signature_algorithms: parseNumericArray(fieldInputs.signature_algorithms),
        alpn_protocols: parseStringArray(fieldInputs.alpn_protocols),
        supported_versions: parseNumericArray(fieldInputs.supported_versions),
        key_share_groups: parseNumericArray(fieldInputs.key_share_groups),
        psk_modes: parseNumericArray(fieldInputs.psk_modes),
        extensions: parseNumericArray(fieldInputs.extensions),
      }

      if (showEditModal.value && editingProfile.value) {
        await adminAPI.tlsFingerprintProfiles.update(editingProfile.value.id, data)
        appStore.showSuccess(t('admin.tlsFingerprintProfiles.updateSuccess'))
      } else {
        await adminAPI.tlsFingerprintProfiles.create(data)
        appStore.showSuccess(t('admin.tlsFingerprintProfiles.createSuccess'))
      }

      closeFormModal()
      loadProfiles()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.tlsFingerprintProfiles.saveFailed'))
      console.error('Error saving TLS fingerprint profile:', error)
    } finally {
      submitting.value = false
    }
  }

  const confirmDelete = async () => {
    if (!deletingProfile.value) return

    try {
      await adminAPI.tlsFingerprintProfiles.delete(deletingProfile.value.id)
      appStore.showSuccess(t('admin.tlsFingerprintProfiles.deleteSuccess'))
      showDeleteDialog.value = false
      deletingProfile.value = null
      loadProfiles()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.tlsFingerprintProfiles.deleteFailed'))
      console.error('Error deleting TLS fingerprint profile:', error)
    }
  }

  const $ = ui.bindings({
    t,
    showCreateModal,
    loading,
    profiles,
    handleEdit,
    handleDelete,
    showEditModal,
    closeFormModal,
    handleSubmit,
    submitting,
    handleYamlPaste,
    yamlInput,
    parseYamlInput,
    form,
    fieldInputs,
    showDeleteDialog,
    deletingProfile,
    confirmDelete,
  })
  return () => (
    <BaseDialog
      {...ui.props({
        show: ctx.props.show,
        title: $.t('admin.tlsFingerprintProfiles.title'),
        width: 'wide',
        onClose: () => {
          ctx.emit('close')
        },
        slots: {
          footer: () => (
            <div className="components-admin-tlsfingerprint-profiles-modal__panel-12">
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    onClick: () => {
                      ctx.emit('close')
                    },
                    className: 'btn btn-secondary',
                  })}
                >
                  {ui.text($.t('common.close'))}
                </LiquidButton>
              }
            </div>
          ),
        },
      })}
    >
      {
        <div className="components-admin-tlsfingerprint-profiles-modal__panel">
          {
            <div className="components-admin-tlsfingerprint-profiles-modal__panel-2">
              {
                <p className="components-admin-tlsfingerprint-profiles-modal__description">
                  {ui.text($.t('admin.tlsFingerprintProfiles.description'))}
                </p>
              }
              {
                <LiquidButton
                  {...ui.props({
                    size: 'sm',
                    onClick: () => {
                      $.showCreateModal = true
                    },
                    className: 'btn btn-primary btn-sm',
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        name: 'plus',
                        size: 'sm',
                        className: 'components-admin-tlsfingerprint-profiles-modal__icon',
                      })}
                    />
                  }{' '}
                  {ui.text($.t('admin.tlsFingerprintProfiles.createProfile'))}
                </LiquidButton>
              }
            </div>
          }
          {$.loading ? (
            <div className="components-admin-tlsfingerprint-profiles-modal__panel-3">
              {
                <Icon
                  {...ui.props({
                    name: 'refresh',
                    size: 'lg',
                    className: 'components-admin-tlsfingerprint-profiles-modal__icon-2',
                  })}
                />
              }
            </div>
          ) : $.profiles.length === 0 ? (
            <div className="components-admin-tlsfingerprint-profiles-modal__panel-4">
              {
                <div className="components-admin-tlsfingerprint-profiles-modal__panel-5">
                  {
                    <Icon
                      {...ui.props({
                        name: 'shield',
                        size: 'lg',
                        className: 'components-admin-tlsfingerprint-profiles-modal__icon-3',
                      })}
                    />
                  }
                </div>
              }
              {
                <h4 className="components-admin-tlsfingerprint-profiles-modal__heading">
                  {ui.text($.t('admin.tlsFingerprintProfiles.noProfiles'))}
                </h4>
              }
              {
                <p className="components-admin-tlsfingerprint-profiles-modal__description">
                  {ui.text($.t('admin.tlsFingerprintProfiles.createFirstProfile'))}
                </p>
              }
            </div>
          ) : (
            <div className="components-admin-tlsfingerprint-profiles-modal__panel-6">
              {
                <table className="components-admin-tlsfingerprint-profiles-modal__table">
                  {
                    <thead className="components-admin-tlsfingerprint-profiles-modal__header">
                      {
                        <tr>
                          {
                            <th className="components-admin-tlsfingerprint-profiles-modal__heading-2">
                              {ui.text($.t('admin.tlsFingerprintProfiles.columns.name'))}
                            </th>
                          }
                          {
                            <th className="components-admin-tlsfingerprint-profiles-modal__heading-2">
                              {ui.text($.t('admin.tlsFingerprintProfiles.columns.description'))}
                            </th>
                          }
                          {
                            <th className="components-admin-tlsfingerprint-profiles-modal__heading-2">
                              {ui.text($.t('admin.tlsFingerprintProfiles.columns.grease'))}
                            </th>
                          }
                          {
                            <th className="components-admin-tlsfingerprint-profiles-modal__heading-2">
                              {ui.text($.t('admin.tlsFingerprintProfiles.columns.alpn'))}
                            </th>
                          }
                          {
                            <th className="components-admin-tlsfingerprint-profiles-modal__heading-2">
                              {ui.text($.t('admin.tlsFingerprintProfiles.columns.actions'))}
                            </th>
                          }
                        </tr>
                      }
                    </thead>
                  }
                  {
                    <tbody className="components-admin-tlsfingerprint-profiles-modal__body">
                      {ui.list($.profiles, (profile) => (
                        <tr key={profile.id} className="components-admin-tlsfingerprint-profiles-modal__row">
                          {
                            <td className="components-admin-tlsfingerprint-profiles-modal__cell">
                              {
                                <div className="components-admin-tlsfingerprint-profiles-modal__panel-7">
                                  {ui.text(profile.name)}
                                </div>
                              }
                            </td>
                          }
                          {
                            <td className="components-admin-tlsfingerprint-profiles-modal__cell">
                              {profile.description ? (
                                <div className="components-admin-tlsfingerprint-profiles-modal__panel-8">
                                  {ui.text(profile.description)}
                                </div>
                              ) : (
                                <div className="components-admin-tlsfingerprint-profiles-modal__panel-9">
                                  {'—'}
                                </div>
                              )}
                            </td>
                          }
                          {
                            <td className="components-admin-tlsfingerprint-profiles-modal__cell">
                              {
                                <Icon
                                  {...ui.props({
                                    name: profile.enable_grease ? 'check' : 'lock',
                                    size: 'sm',
                                    className: profile.enable_grease
                                      ? 'components-admin-tlsfingerprint-profiles-modal__icon-5'
                                      : 'components-admin-tlsfingerprint-profiles-modal__icon-3',
                                  })}
                                />
                              }
                            </td>
                          }
                          {
                            <td className="components-admin-tlsfingerprint-profiles-modal__cell">
                              {profile.alpn_protocols?.length ? (
                                <div className="components-admin-tlsfingerprint-profiles-modal__panel-10">
                                  {ui.list(profile.alpn_protocols.slice(0, 3), (proto) => (
                                    <span
                                      key={proto}
                                      className="components-admin-tlsfingerprint-profiles-modal__text badge badge-primary"
                                    >
                                      {ui.text(proto)}
                                    </span>
                                  ))}
                                  {profile.alpn_protocols.length > 3 ? (
                                    <span className="components-admin-tlsfingerprint-profiles-modal__text-2">
                                      {' +'}
                                      {ui.text(profile.alpn_protocols.length - 3)}
                                    </span>
                                  ) : null}
                                </div>
                              ) : (
                                <div className="components-admin-tlsfingerprint-profiles-modal__panel-9">
                                  {'—'}
                                </div>
                              )}
                            </td>
                          }
                          {
                            <td className="components-admin-tlsfingerprint-profiles-modal__cell">
                              {
                                <div className="components-admin-tlsfingerprint-profiles-modal__panel-11">
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'ghost',
                                        onClick: () => {
                                          $.handleEdit(profile)
                                        },
                                        className: 'components-admin-tlsfingerprint-profiles-modal__action',
                                        title: $.t('common.edit'),
                                      })}
                                    >
                                      {<Icon {...ui.props({ name: 'edit', size: 'sm' })} />}
                                    </LiquidButton>
                                  }
                                  {
                                    <LiquidButton
                                      {...ui.props({
                                        variant: 'ghost',
                                        onClick: () => {
                                          $.handleDelete(profile)
                                        },
                                        className: 'components-admin-tlsfingerprint-profiles-modal__action-2',
                                        title: $.t('common.delete'),
                                      })}
                                    >
                                      {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}
                                    </LiquidButton>
                                  }
                                </div>
                              }
                            </td>
                          }
                        </tr>
                      ))}
                    </tbody>
                  }
                </table>
              }
            </div>
          )}
        </div>
      }
      {
        <BaseDialog
          {...ui.props({
            show: $.showCreateModal || $.showEditModal,
            title: $.showEditModal
              ? $.t('admin.tlsFingerprintProfiles.editProfile')
              : $.t('admin.tlsFingerprintProfiles.createProfile'),
            width: 'wide',
            zIndex: 60,
            onClose: $.closeFormModal,
            slots: {
              footer: () => (
                <div className="components-admin-tlsfingerprint-profiles-modal__panel-16">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'outline',
                        onClick: $.closeFormModal,
                        type: 'button',
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        onClick: $.handleSubmit,
                        disabled: $.submitting,
                        className: 'btn btn-primary',
                      })}
                    >
                      {$.submitting ? (
                        <Icon
                          {...ui.props({
                            name: 'refresh',
                            size: 'sm',
                            className: 'components-admin-tlsfingerprint-profiles-modal__icon-4',
                          })}
                        />
                      ) : null}{' '}
                      {ui.text($.showEditModal ? $.t('common.update') : $.t('common.create'))}
                    </LiquidButton>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <form
              {...ui.dom({
                onSubmit: ui.event(['prevent'], $.handleSubmit),
                className: 'components-admin-tlsfingerprint-profiles-modal__panel',
              })}
            >
              {
                <div>
                  {
                    <label className="input-label">
                      {ui.text($.t('admin.tlsFingerprintProfiles.form.pasteYaml'))}
                    </label>
                  }
                  {
                    <textarea
                      {...ui.dom(
                        {
                          rows: '4',
                          className: 'components-admin-tlsfingerprint-profiles-modal__field input',
                          placeholder: $.t('admin.tlsFingerprintProfiles.form.pasteYamlPlaceholder'),
                          onPaste: $.handleYamlPaste,
                        },
                        ui.control(
                          'textarea',
                          '',
                          $.yamlInput,
                          ($next: any) => {
                            $.yamlInput = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <div className="components-admin-tlsfingerprint-profiles-modal__panel-13">
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            size: 'sm',
                            type: 'button',
                            onClick: $.parseYamlInput,
                            className: 'btn btn-secondary btn-sm',
                          })}
                        >
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.parseYaml'))}
                        </LiquidButton>
                      }
                      {
                        <p className="components-admin-tlsfingerprint-profiles-modal__description-2">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.pasteYamlHint'))}{' '}
                          {
                            <a
                              {...ui.dom({
                                href: 'https://tls.sub2api.org',
                                target: '_blank',
                                rel: 'noopener noreferrer',
                                className: 'components-admin-tlsfingerprint-profiles-modal__link',
                              })}
                            >
                              {ui.text($.t('admin.tlsFingerprintProfiles.form.openCollector'))}
                            </a>
                          }
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {<hr className="components-admin-tlsfingerprint-profiles-modal__hr" />}
              {
                <div className="components-admin-tlsfingerprint-profiles-modal__panel-14">
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.name'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              type: 'text',
                              required: true,
                              className: 'input',
                              placeholder: $.t('admin.tlsFingerprintProfiles.form.namePlaceholder'),
                            },
                            ui.control(
                              'input',
                              'text',
                              $.form.name,
                              ($next: any) => {
                                $.form.name = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.description'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            {
                              type: 'text',
                              className: 'input',
                              placeholder: $.t('admin.tlsFingerprintProfiles.form.descriptionPlaceholder'),
                            },
                            ui.control(
                              'input',
                              'text',
                              $.form.description,
                              ($next: any) => {
                                $.form.description = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="components-admin-tlsfingerprint-profiles-modal__panel-15">
                  {
                    <LiquidButton
                      {...ui.props({
                        variant: 'ghost',
                        type: 'button',
                        onClick: () => {
                          $.form.enable_grease = !$.form.enable_grease
                        },
                        className: [
                          'components-admin-tlsfingerprint-profiles-modal__action-3',
                          $.form.enable_grease
                            ? 'components-admin-tlsfingerprint-profiles-modal__action-4'
                            : 'components-admin-tlsfingerprint-profiles-modal__action-5',
                        ],
                      })}
                    >
                      {
                        <span
                          {...ui.dom({
                            className: [
                              'components-admin-tlsfingerprint-profiles-modal__text-4',
                              $.form.enable_grease
                                ? 'toggle-thumb--on'
                                : 'components-admin-tlsfingerprint-profiles-modal__text-5',
                            ],
                          })}
                        />
                      }
                    </LiquidButton>
                  }
                  {
                    <div>
                      {
                        <span className="components-admin-tlsfingerprint-profiles-modal__text-3">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.enableGrease'))}
                        </span>
                      }
                      {
                        <p className="components-admin-tlsfingerprint-profiles-modal__description-2">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.enableGreaseHint'))}
                        </p>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div className="components-admin-tlsfingerprint-profiles-modal__panel-14">
                  {
                    <div>
                      {
                        <label className="components-admin-tlsfingerprint-profiles-modal__text input-label">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.cipherSuites'))}
                        </label>
                      }
                      {
                        <textarea
                          {...ui.dom(
                            {
                              rows: '2',
                              className: 'components-admin-tlsfingerprint-profiles-modal__field input',
                              placeholder: '0x1301, 0x1302, 0xc02c',
                            },
                            ui.control(
                              'textarea',
                              '',
                              $.fieldInputs.cipher_suites,
                              ($next: any) => {
                                $.fieldInputs.cipher_suites = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p className="components-admin-tlsfingerprint-profiles-modal__text input-hint">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.cipherSuitesHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="components-admin-tlsfingerprint-profiles-modal__text input-label">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.curves'))}
                        </label>
                      }
                      {
                        <textarea
                          {...ui.dom(
                            {
                              rows: '2',
                              className: 'components-admin-tlsfingerprint-profiles-modal__field input',
                              placeholder: '29, 23, 24',
                            },
                            ui.control(
                              'textarea',
                              '',
                              $.fieldInputs.curves,
                              ($next: any) => {
                                $.fieldInputs.curves = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                      {
                        <p className="components-admin-tlsfingerprint-profiles-modal__text input-hint">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.curvesHint'))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="components-admin-tlsfingerprint-profiles-modal__text input-label">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.signatureAlgorithms'))}
                        </label>
                      }
                      {
                        <textarea
                          {...ui.dom(
                            {
                              rows: '2',
                              className: 'components-admin-tlsfingerprint-profiles-modal__field input',
                              placeholder: '0x0403, 0x0804, 0x0401',
                            },
                            ui.control(
                              'textarea',
                              '',
                              $.fieldInputs.signature_algorithms,
                              ($next: any) => {
                                $.fieldInputs.signature_algorithms = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="components-admin-tlsfingerprint-profiles-modal__text input-label">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.supportedVersions'))}
                        </label>
                      }
                      {
                        <textarea
                          {...ui.dom(
                            {
                              rows: '2',
                              className: 'components-admin-tlsfingerprint-profiles-modal__field input',
                              placeholder: '0x0304, 0x0303',
                            },
                            ui.control(
                              'textarea',
                              '',
                              $.fieldInputs.supported_versions,
                              ($next: any) => {
                                $.fieldInputs.supported_versions = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="components-admin-tlsfingerprint-profiles-modal__text input-label">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.keyShareGroups'))}
                        </label>
                      }
                      {
                        <textarea
                          {...ui.dom(
                            {
                              rows: '2',
                              className: 'components-admin-tlsfingerprint-profiles-modal__field input',
                              placeholder: '29, 23',
                            },
                            ui.control(
                              'textarea',
                              '',
                              $.fieldInputs.key_share_groups,
                              ($next: any) => {
                                $.fieldInputs.key_share_groups = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="components-admin-tlsfingerprint-profiles-modal__text input-label">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.extensions'))}
                        </label>
                      }
                      {
                        <textarea
                          {...ui.dom(
                            {
                              rows: '2',
                              className: 'components-admin-tlsfingerprint-profiles-modal__field input',
                              placeholder: '0x0000, 0x0005, 0x000a',
                            },
                            ui.control(
                              'textarea',
                              '',
                              $.fieldInputs.extensions,
                              ($next: any) => {
                                $.fieldInputs.extensions = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="components-admin-tlsfingerprint-profiles-modal__text input-label">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.pointFormats'))}
                        </label>
                      }
                      {
                        <textarea
                          {...ui.dom(
                            {
                              rows: '2',
                              className: 'components-admin-tlsfingerprint-profiles-modal__field input',
                              placeholder: '0',
                            },
                            ui.control(
                              'textarea',
                              '',
                              $.fieldInputs.point_formats,
                              ($next: any) => {
                                $.fieldInputs.point_formats = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                  {
                    <div>
                      {
                        <label className="components-admin-tlsfingerprint-profiles-modal__text input-label">
                          {ui.text($.t('admin.tlsFingerprintProfiles.form.pskModes'))}
                        </label>
                      }
                      {
                        <textarea
                          {...ui.dom(
                            {
                              rows: '2',
                              className: 'components-admin-tlsfingerprint-profiles-modal__field input',
                              placeholder: '1',
                            },
                            ui.control(
                              'textarea',
                              '',
                              $.fieldInputs.psk_modes,
                              ($next: any) => {
                                $.fieldInputs.psk_modes = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                </div>
              }
              {
                <div>
                  {
                    <label className="components-admin-tlsfingerprint-profiles-modal__text input-label">
                      {ui.text($.t('admin.tlsFingerprintProfiles.form.alpnProtocols'))}
                    </label>
                  }
                  {
                    <textarea
                      {...ui.dom(
                        {
                          rows: '2',
                          className: 'components-admin-tlsfingerprint-profiles-modal__field input',
                          placeholder: 'h2, http/1.1',
                        },
                        ui.control(
                          'textarea',
                          '',
                          $.fieldInputs.alpn_protocols,
                          ($next: any) => {
                            $.fieldInputs.alpn_protocols = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                </div>
              }
            </form>
          }
        </BaseDialog>
      }
      {
        <ConfirmDialog
          {...ui.props({
            show: $.showDeleteDialog,
            title: $.t('admin.tlsFingerprintProfiles.deleteProfile'),
            message: $.t('admin.tlsFingerprintProfiles.deleteConfirmMessage', {
              name: $.deletingProfile?.name,
            }),
            confirmText: $.t('common.delete'),
            cancelText: $.t('common.cancel'),
            danger: true,
            onConfirm: $.confirmDelete,
            onCancel: () => {
              $.showDeleteDialog = false
            },
          })}
        />
      }
    </BaseDialog>
  )
})
