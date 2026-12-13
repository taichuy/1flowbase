import { LocalPagedTable } from '../../../../shared/ui/data-table/LocalPagedTable';
import type {
  ApplicationTemplateReference,
  PortableTemplatePackage,
  PortableTemplateSelection
} from '@1flowbase/api-client';
import DownOutlined from '@ant-design/icons/es/icons/DownOutlined';
import RightOutlined from '@ant-design/icons/es/icons/RightOutlined';
import {
  Alert,
  Button,
  Form,
  Modal,
  Select,
  Spin,
  Table,
  TreeSelect
} from 'antd';
import type { ColumnsType } from 'antd/es/table';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useAuthStore } from '../../../../state/auth-store';
import { useConsoleOperationAccess } from '../../../../state/console-operation-access';
import { useSystemTemplates } from '../../api/system-templates/useSystemTemplates';
import { readTemplateFile, templateArchiveBlob } from './archive';
import {
  buildTemplateResourceIndex,
  extractConflictIdentifiers,
  formatDownloadError,
  formatTemplateMessages,
  resourceKindLabel
} from './presentation';
import './system-template-dialog.css';

const emptySelection = (): PortableTemplateSelection => ({
  page_ids: [],
  application_ids: [],
  data_model_ids: [],
  theme_preset_ids: [],
  mcp_instance_ids: [],
  i18n_keys: []
});

const DIALOG_STYLES = {
  container: {
    display: 'flex',
    flexDirection: 'column' as const,
    maxHeight: 'var(--system-template-dialog-max-height, min(84dvh, 780px))',
    padding: 0,
    overflow: 'hidden'
  },
  header: {
    margin: 0,
    padding: '16px 20px 12px',
    borderBottom: '1px solid var(--border-subtle)',
    flexShrink: 0
  },
  body: {
    display: 'flex',
    flexDirection: 'column' as const,
    flex: '1 1 auto',
    minHeight: 0,
    overflow: 'hidden',
    padding: 0
  },
  footer: {
    margin: 0,
    padding: 0,
    flexShrink: 0
  }
};

type PreviewEffectRow = {
  kind: string;
  source_id: string;
  target_id: string | null;
  action: string;
  reason?: string | null;
};

type InstallEffectRow = {
  kind: string;
  source_id: string;
  target_id?: string | null;
  action: string;
  reason?: string;
};

export function SystemTemplateDialog({
  mode,
  file,
  template,
  canInstall = true,
  onClose
}: {
  mode: 'export' | 'import';
  file?: File;
  template?: { name: string; body: ApplicationTemplateReference };
  canInstall?: boolean;
  onClose: () => void;
}) {
  const { t } = useTranslation('settingsSystemTemplates');
  const can = useConsoleOperationAccess();
  const canPreview = can('system_templates.preview');
  const canDownload = can('system_templates.download');
  const canExport = can('system_templates.export');
  const canInstallTemplate = canInstall && can('system_templates.install');

  const effectLabel = (action: string) => {
    switch (action) {
      case 'skip':
        return t('effect_skip');
      case 'unchanged':
        return t('effect_unchanged');
      case 'update':
        return t('effect_update');
      case 'create':
        return t('effect_create');
      default:
        return t('effect_unknown');
    }
  };

  const effectDotVariant = (action: string, hasConflict: boolean) => {
    if (hasConflict) return 'conflict';
    switch (action) {
      case 'create':
        return 'create';
      case 'update':
        return 'update';
      case 'skip':
        return 'skip';
      default:
        return 'neutral';
    }
  };

  const reasonLabel = (reason?: string | null) => {
    switch (reason) {
      case 'user_modified':
        return t('skip_local_modified');
      case 'unknown_baseline':
        return t('skip_missing_baseline');
      case 'compatible_existing':
        return t('skip_compatible_existing');
      case 'user_deleted':
        return t('skip_user_deleted');
      case 'pending_write':
        return t('skip_pending_write');
      case undefined:
      case null:
        return null;
      default:
        return t('skip_preserved');
    }
  };

  const exportOpen = mode === 'export';
  const csrfToken = useAuthStore((state) => state.csrfToken);
  const [selection, setSelection] = useState(emptySelection);
  const [importFile, setImportFile] = useState<{
    name: string;
    body: PortableTemplatePackage;
  }>();
  const [reading, setReading] = useState(false);
  const [fileError, setFileError] = useState(false);
  const [downloadError, setDownloadError] = useState(false);
  const [prepareErrorMessage, setPrepareErrorMessage] = useState<string | null>(
    null
  );
  const [rulesOpen, setRulesOpen] = useState(false);
  const [referenceMapOpen, setReferenceMapOpen] = useState(false);

  const {
    catalog,
    exportMutation,
    downloadMutation,
    previewMutation,
    installMutation
  } = useSystemTemplates(exportOpen && can('system_templates.catalog'));
  const preview = previewMutation.data;
  const result = installMutation.data;
  const busy =
    reading || previewMutation.isPending || installMutation.isPending;
  const { mutate: previewFile, reset: resetPreview } = previewMutation;
  const { reset: resetInstall } = installMutation;
  const { mutateAsync: downloadTemplate, reset: resetDownload } =
    downloadMutation;

  // Reuse this dialog's in-flight download across StrictMode effect replays.
  const pendingDownload = useRef<{
    template: NonNullable<typeof template>;
    promise: Promise<PortableTemplatePackage>;
  } | null>(null);

  const missingInspectGrant =
    Boolean(template || file) && (!canPreview || (Boolean(template) && !canDownload));

  useEffect(() => {
    let cancelled = false;
    setFileError(false);
    setPrepareErrorMessage(null);
    setReading(false);
    setImportFile(undefined);
    setReferenceMapOpen(false);
    resetPreview();
    resetInstall();
    resetDownload();
    if ((!template && !file) || !canPreview || (template && !canDownload)) return;
    setReading(true);
    if (template && pendingDownload.current?.template !== template) {
      pendingDownload.current = {
        template,
        promise: downloadTemplate(template.body)
      };
    }
    const prepare = template
      ? pendingDownload.current!.promise
      : readTemplateFile(file!);
    void prepare
      .then((body) => {
        if (cancelled) return;
        setImportFile({ name: template?.name ?? file!.name, body });
        previewFile(body);
      })
      .catch((error) => {
        if (cancelled) return;
        if (template) setPrepareErrorMessage(formatDownloadError(error, t));
        else setFileError(true);
      })
      .finally(() => {
        if (!cancelled) setReading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [
    file,
    template,
    canPreview,
    canDownload,
    downloadTemplate,
    previewFile,
    resetPreview,
    resetInstall,
    resetDownload,
    t
  ]);

  const resourceIndex = useMemo(
    () =>
      importFile ? buildTemplateResourceIndex(importFile.body) : new Map(),
    [importFile]
  );

  const conflictTokens = useMemo(
    () =>
      preview ? extractConflictIdentifiers(preview.failures) : new Set<string>(),
    [preview]
  );

  const formattedPreviewFailures = useMemo(
    () => (preview ? formatTemplateMessages(preview.failures, t) : []),
    [preview, t]
  );

  const formattedPreviewWarnings = useMemo(
    () => (preview ? formatTemplateMessages(preview.warnings, t) : []),
    [preview, t]
  );

  const formattedResultFailures = useMemo(
    () => (result ? formatTemplateMessages(result.failures, t) : []),
    [result, t]
  );

  const countPills = useMemo(() => {
    if (!preview) return [];
    const entries = [
      { key: 'pages', label: t('pages'), count: preview.counts.pages },
      {
        key: 'applications',
        label: t('applications'),
        count: preview.counts.applications
      },
      {
        key: 'data_models',
        label: t('data_models'),
        count: preview.counts.data_models
      },
      {
        key: 'theme_presets',
        label: t('theme_presets'),
        count: preview.counts.theme_presets
      },
      {
        key: 'mcp_instances',
        label: t('mcp_instances'),
        count: preview.counts.mcp_instances
      },
      {
        key: 'i18n_entries',
        label: t('translation_entries'),
        count: preview.counts.i18n_entries
      }
    ];
    return entries.filter((entry) => entry.count > 0);
  }, [preview, t]);

  const previewHasReason = useMemo(
    () => Boolean(preview?.effects.some((item) => Boolean(item.reason))),
    [preview]
  );

  const resultRows = useMemo<InstallEffectRow[]>(() => {
    if (!result) return [];
    return [
      ...result.created.map((item) => ({ ...item, action: 'create' })),
      ...result.updated.map((item) => ({ ...item, action: 'update' })),
      ...result.skipped.map((item) => ({ ...item, action: 'skip' }))
    ];
  }, [result]);

  const resultHasReason = useMemo(
    () => resultRows.some((item) => Boolean(item.reason)),
    [resultRows]
  );

  const referenceEntries = useMemo(
    () => (result ? Object.entries(result.id_map) : []),
    [result]
  );

  const selectedExportCount = useMemo(
    () =>
      Object.values(selection).reduce((total, items) => total + items.length, 0),
    [selection]
  );

  const isRowConflicted = (kind: string, sourceId: string) => {
    if (!conflictTokens.size) return false;
    if (conflictTokens.has(sourceId)) return true;
    const meta = resourceIndex.get(`${kind}:${sourceId}`);
    if (!meta) return false;
    return Boolean(
      (meta.code && conflictTokens.has(meta.code)) ||
        conflictTokens.has(meta.title)
    );
  };

  const renderResourceCell = (kind: string, sourceId: string) => {
    const meta = resourceIndex.get(`${kind}:${sourceId}`);
    if (!meta || meta.title === sourceId) {
      return (
        <span
          className="system-template-dialog__resource-code"
          title={sourceId}
        >
          {sourceId}
        </span>
      );
    }
    const secondary = meta.code && meta.code !== meta.title ? meta.code : sourceId;
    return (
      <div className="system-template-dialog__resource">
        <span
          className="system-template-dialog__resource-name"
          title={meta.title}
        >
          {meta.title}
        </span>
        <span
          className="system-template-dialog__resource-code"
          title={sourceId}
        >
          {secondary}
        </span>
      </div>
    );
  };

  const previewColumns: ColumnsType<PreviewEffectRow> = [
    {
      title: t('kind'),
      dataIndex: 'kind',
      width: 112,
      render: (kind: string) => (
        <span className="system-template-dialog__kind-tag">
          {resourceKindLabel(kind, t)}
        </span>
      )
    },
    {
      title: t('resource'),
      dataIndex: 'source_id',
      render: (sourceId: string, record) =>
        renderResourceCell(record.kind, sourceId)
    },
    {
      title: t('action'),
      dataIndex: 'action',
      width: 148,
      render: (action: string, record) => {
        const conflicted = isRowConflicted(record.kind, record.source_id);
        return (
          <span className="system-template-dialog__effect">
            <span
              className={`system-template-dialog__effect-dot system-template-dialog__effect-dot--${effectDotVariant(action, conflicted)}`}
              aria-hidden="true"
            />
            <span className="system-template-dialog__effect-text">
              {effectLabel(action)}
            </span>
            {conflicted ? (
              <span className="system-template-dialog__conflict-badge">
                {t('effect_conflict')}
              </span>
            ) : null}
          </span>
        );
      }
    },
    ...(previewHasReason
      ? [
          {
            title: t('reason'),
            dataIndex: 'reason',
            render: (reason?: string | null) => reasonLabel(reason)
          }
        ]
      : [])
  ];

  const resultColumns: ColumnsType<InstallEffectRow> = [
    {
      title: t('kind'),
      dataIndex: 'kind',
      width: 108,
      render: (kind: string) => (
        <span className="system-template-dialog__kind-tag">
          {resourceKindLabel(kind, t)}
        </span>
      )
    },
    {
      title: t('source_id'),
      dataIndex: 'source_id',
      render: (sourceId: string, record) =>
        renderResourceCell(record.kind, sourceId)
    },
    {
      title: t('target_id'),
      dataIndex: 'target_id',
      render: (targetId?: string | null) =>
        targetId ? (
          <span
            className="system-template-dialog__resource-code"
            title={targetId}
          >
            {targetId}
          </span>
        ) : null
    },
    {
      title: t('action'),
      dataIndex: 'action',
      width: 120,
      render: (action: string) => (
        <span className="system-template-dialog__effect">
          <span
            className={`system-template-dialog__effect-dot system-template-dialog__effect-dot--${effectDotVariant(action, false)}`}
            aria-hidden="true"
          />
          <span className="system-template-dialog__effect-text">
            {effectLabel(action)}
          </span>
        </span>
      )
    },
    ...(resultHasReason
      ? [
          {
            title: t('reason'),
            dataIndex: 'reason',
            render: (reason?: string) => reasonLabel(reason)
          }
        ]
      : [])
  ];

  const download = async () => {
    if (!canExport) return;
    setDownloadError(false);
    try {
      const body = await exportMutation.mutateAsync(selection);
      const url = URL.createObjectURL(templateArchiveBlob(body.archive_base64));
      const anchor = document.createElement('a');
      anchor.href = url;
      anchor.download = body.file_name;
      anchor.click();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      onClose();
      setSelection(emptySelection());
    } catch {
      setDownloadError(true);
    }
  };

  const installDisabled =
    busy ||
    !canInstallTemplate ||
    !csrfToken ||
    !preview?.valid ||
    Boolean(preview.failures.length) ||
    Boolean(result) ||
    installMutation.isError;

  const footerStatus = (() => {
    if (installMutation.isPending) {
      return { text: t('footer_installing'), tone: 'neutral' as const };
    }
    if (result) {
      return result.complete
        ? { text: t('footer_done'), tone: 'success' as const }
        : { text: t('footer_partial'), tone: 'error' as const };
    }
    if (previewMutation.isPending) {
      return { text: t('footer_preview_loading'), tone: 'neutral' as const };
    }
    if (preview && (!preview.valid || preview.failures.length > 0)) {
      return {
        text: t('footer_blocked_conflicts', {
          count: Math.max(preview.failures.length, 1)
        }),
        tone: 'error' as const
      };
    }
    if (preview && !canInstallTemplate) {
      return {
        text: t('footer_no_install_permission'),
        tone: 'neutral' as const
      };
    }
    if (preview) {
      return {
        text: t('footer_ready_changes', { count: preview.effects.length }),
        tone: 'neutral' as const
      };
    }
    return null;
  })();

  const importFooter = (
    <div className="system-template-dialog__footer">
      <div
        className={`system-template-dialog__footer-status${
          footerStatus?.tone === 'error'
            ? ' system-template-dialog__footer-status--error'
            : footerStatus?.tone === 'success'
              ? ' system-template-dialog__footer-status--success'
              : ''
        }`}
      >
        {footerStatus?.text ?? ''}
      </div>
      <div className="system-template-dialog__footer-actions">
        <Button disabled={busy} onClick={onClose}>
          {t('close')}
        </Button>
        {importFile ? (
          <Button
            type="primary"
            loading={installMutation.isPending}
            disabled={installDisabled}
            onClick={() => {
              if (canInstallTemplate) installMutation.mutate(importFile.body);
            }}
          >
            {template ? t('confirm_install') : t('install')}
          </Button>
        ) : null}
      </div>
    </div>
  );

  const exportFooter = (
    <div className="system-template-dialog__footer">
      <div className="system-template-dialog__footer-status">
        {t('selected_count', { count: selectedExportCount })}
      </div>
      <div className="system-template-dialog__footer-actions">
        <Button disabled={exportMutation.isPending} onClick={onClose}>
          {t('cancel')}
        </Button>
        <Button
          type="primary"
          loading={exportMutation.isPending}
          disabled={
            !canExport ||
            catalog.isLoading ||
            catalog.isError ||
            selectedExportCount === 0
          }
          onClick={() => void download()}
        >
          {t('download')}
        </Button>
      </div>
    </div>
  );

  return (
    <>
      <Modal
        open={mode === 'import'}
        centered
        width={760}
        className="system-template-dialog"
        styles={DIALOG_STYLES}
        title={template ? t('install') : t('import')}
        footer={importFooter}
        closable={!busy}
        mask={{ closable: !busy }}
        keyboard={!busy}
        onCancel={() => {
          if (!busy) onClose();
        }}
      >
        <div className="system-template-dialog__scroll">
          <div className="system-template-dialog__rule-bar">
            <div className="system-template-dialog__rule-head">
              <div className="system-template-dialog__title">
                {importFile ? (
                  <span
                    className="system-template-dialog__title-pill"
                    title={importFile.name}
                  >
                    {importFile.name}
                  </span>
                ) : null}
                <p className="system-template-dialog__rule-summary">
                  {t('rules_summary')}
                </p>
              </div>
              <button
                type="button"
                className="system-template-dialog__rule-toggle"
                aria-expanded={rulesOpen}
                onClick={() => setRulesOpen((open) => !open)}
              >
                {rulesOpen ? <DownOutlined /> : <RightOutlined />}
                <span>{t('rules_toggle')}</span>
              </button>
            </div>
            {rulesOpen ? (
              <ul className="system-template-dialog__rule-list">
                <li>{t('structure_notice')}</li>
                <li>{t('merge_notice')}</li>
                <li>{t('plugin_notice')}</li>
              </ul>
            ) : null}
          </div>

          {missingInspectGrant ? (
            <Alert
              type="warning"
              showIcon
              title={t('download_access_denied')}
            />
          ) : null}

          {reading ? (
            <div className="system-template-dialog__loading" role="status">
              <Spin size="small" />
              <span>{template ? t('downloading') : file?.name}</span>
            </div>
          ) : null}

          {prepareErrorMessage ? (
            <Alert type="error" showIcon title={prepareErrorMessage} />
          ) : null}

          {fileError ? (
            <Alert type="error" showIcon title={t('invalid_file')} />
          ) : null}

          {importFile ? (
            <>
              {previewMutation.isError ? (
                <Alert
                  type="error"
                  showIcon
                  title={
                    template ? t('catalog_preview_failed') : t('preview_failed')
                  }
                />
              ) : null}

              {previewMutation.isPending ? (
                <div className="system-template-dialog__loading" role="status">
                  <Spin size="small" />
                  <span>{t('footer_preview_loading')}</span>
                </div>
              ) : null}

              {preview ? (
                <div className="system-template-dialog__section">
                  <div className="system-template-dialog__section-head">
                    <h4 className="system-template-dialog__section-title">
                      {t('preview')}
                    </h4>
                    {countPills.length > 0 ? (
                      <div className="system-template-dialog__pills">
                        {countPills.map((pill) => (
                          <span
                            key={pill.key}
                            className="system-template-dialog__pill"
                          >
                            <span>{pill.label}</span>
                            <span className="system-template-dialog__pill-count">
                              {pill.count}
                            </span>
                          </span>
                        ))}
                      </div>
                    ) : (
                      <span className="system-template-dialog__empty-hint">
                        {t('summary_empty')}
                      </span>
                    )}
                  </div>

                  {formattedPreviewFailures.length > 0 ||
                  formattedPreviewWarnings.length > 0 ? (
                    <div className="system-template-dialog__alerts">
                      {formattedPreviewFailures.map((failure) => (
                        <Alert
                          key={`failure-${failure.key}`}
                          type="error"
                          showIcon
                          title={failure.text}
                        />
                      ))}
                      {formattedPreviewWarnings.map((warning) => (
                        <Alert
                          key={`warning-${warning.key}`}
                          type="warning"
                          showIcon
                          title={warning.text}
                        />
                      ))}
                    </div>
                  ) : null}

                  {preview.effects.length > 0 ? (
                    <LocalPagedTable
                      size="small"
                      defaultPageSize={8}
                      scroll={{ x: 540 }}
                      dataSource={preview.effects}
                      rowKey={(item) => `${item.kind}:${item.source_id}`}
                      columns={previewColumns}
                    />
                  ) : null}

                  {preview.mcp_shared_tool_impacts.length > 0 ? (
                    <Alert
                      type="warning"
                      showIcon
                      title={t('shared_tool_impact')}
                      description={preview.mcp_shared_tool_impacts.map(
                        (impact) => (
                          <div key={impact.tool_id}>
                            {impact.tool_id}: {impact.instance_ids.join(', ')}
                          </div>
                        )
                      )}
                    />
                  ) : null}

                  {preview.dependencies.length > 0 ? (
                    <div className="system-template-dialog__section">
                      <h4 className="system-template-dialog__section-title">
                        {t('dependencies_title')}
                      </h4>
                      <Table
                        size="small"
                        pagination={false}
                        scroll={{ x: 520 }}
                        dataSource={preview.dependencies}
                        rowKey={(item) =>
                          `${item.plugin_id}:${item.plugin_version}:${item.contribution_code}`
                        }
                        columns={[
                          { title: t('plugin'), dataIndex: 'plugin_id' },
                          { title: t('version'), dataIndex: 'plugin_version' },
                          {
                            title: t('contribution'),
                            dataIndex: 'contribution_code'
                          }
                        ]}
                      />
                    </div>
                  ) : null}
                </div>
              ) : null}

              {installMutation.isError ? (
                <Alert type="error" showIcon title={t('install_unknown')} />
              ) : null}

              {result ? (
                <div className="system-template-dialog__section">
                  <Alert
                    type={result.complete ? 'success' : 'warning'}
                    showIcon
                    title={result.complete ? t('installed') : t('partial')}
                    description={
                      !result.complete ? t('partial_notice') : undefined
                    }
                  />
                  {result.skipped.length > 0 ? (
                    <Alert
                      type="info"
                      showIcon
                      title={t('skipped_notice', {
                        count: result.skipped.length
                      })}
                    />
                  ) : null}
                  {formattedResultFailures.length > 0 ? (
                    <div className="system-template-dialog__alerts">
                      {formattedResultFailures.map((failure) => (
                        <Alert
                          key={`result-${failure.key}`}
                          type="error"
                          showIcon
                          title={failure.text}
                        />
                      ))}
                    </div>
                  ) : null}
                  {resultRows.length > 0 ? (
                    <div className="system-template-dialog__section">
                      <h4 className="system-template-dialog__section-title">
                        {t('result_details')}
                      </h4>
                      <LocalPagedTable
                        size="small"
                        defaultPageSize={10}
                        scroll={{ x: 600 }}
                        dataSource={resultRows}
                        rowKey={(item) => `${item.kind}:${item.source_id}`}
                        columns={resultColumns}
                      />
                    </div>
                  ) : null}
                  {referenceEntries.length > 0 ? (
                    <div className="system-template-dialog__details">
                      <button
                        type="button"
                        className="system-template-dialog__details-trigger"
                        aria-expanded={referenceMapOpen}
                        onClick={() => setReferenceMapOpen((open) => !open)}
                      >
                        <span>{t('reference_map')}</span>
                        <span className="system-template-dialog__details-meta">
                          <span>
                            {t('reference_map_count', {
                              count: referenceEntries.length
                            })}
                          </span>
                          {referenceMapOpen ? (
                            <DownOutlined />
                          ) : (
                            <RightOutlined />
                          )}
                        </span>
                      </button>
                      {referenceMapOpen ? (
                        <div className="system-template-dialog__details-body">
                          {referenceEntries.map(([sourceId, targetId]) => (
                            <div
                              key={sourceId}
                              className="system-template-dialog__id-row"
                            >
                              <span
                                className="system-template-dialog__id-value"
                                title={sourceId}
                              >
                                {sourceId}
                              </span>
                              <span
                                className="system-template-dialog__id-arrow"
                                aria-hidden="true"
                              >
                                →
                              </span>
                              <span
                                className="system-template-dialog__id-value"
                                title={targetId}
                              >
                                {targetId}
                              </span>
                            </div>
                          ))}
                        </div>
                      ) : null}
                    </div>
                  ) : null}
                </div>
              ) : null}
            </>
          ) : null}
        </div>
      </Modal>

      <Modal
        open={exportOpen}
        centered
        width={640}
        className="system-template-dialog"
        styles={DIALOG_STYLES}
        title={t('export')}
        footer={exportFooter}
        closable={!exportMutation.isPending}
        mask={{ closable: !exportMutation.isPending }}
        keyboard={!exportMutation.isPending}
        onCancel={() => {
          if (!exportMutation.isPending) onClose();
        }}
      >
        <div className="system-template-dialog__scroll">
          <p className="system-template-dialog__export-notice">
            {t('selection_notice')}
          </p>
          {catalog.isError ? (
            <Alert
              type="error"
              showIcon
              title={t('catalog_failed')}
              action={
                <Button onClick={() => void catalog.refetch()}>
                  {t('retry')}
                </Button>
              }
            />
          ) : null}
          {exportMutation.isError || downloadError ? (
            <Alert type="error" showIcon title={t('export_failed')} />
          ) : null}
          <Form layout="vertical" disabled={exportMutation.isPending}>
            <Form.Item label={t('pages')}>
              <TreeSelect
                aria-label={t('pages')}
                style={{ width: '100%' }}
                multiple
                treeCheckable
                treeCheckStrictly
                treeDataSimpleMode={{ id: 'id', pId: 'parent_id' }}
                treeData={catalog.data?.pages.map((item) => ({
                  ...item,
                  value: item.id,
                  title: item.name
                }))}
                value={selection.page_ids.map((value) => ({ value }))}
                loading={catalog.isLoading}
                onChange={(values: { value: string }[]) =>
                  setSelection((current) => ({
                    ...current,
                    page_ids: values.map((item) => item.value)
                  }))
                }
              />
            </Form.Item>
            <Form.Item label={t('applications')}>
              <Select
                aria-label={t('applications')}
                mode="multiple"
                optionFilterProp="label"
                loading={catalog.isLoading}
                options={catalog.data?.applications.map((item) => ({
                  value: item.id,
                  label: item.name
                }))}
                value={selection.application_ids}
                onChange={(application_ids: string[]) =>
                  setSelection((current) => ({ ...current, application_ids }))
                }
              />
            </Form.Item>
            <Form.Item label={t('data_models')}>
              <Select
                aria-label={t('data_models')}
                mode="multiple"
                optionFilterProp="label"
                loading={catalog.isLoading}
                options={catalog.data?.data_models.map((item) => ({
                  value: item.id,
                  label: `${item.name}${item.code ? ` (${item.code})` : ''}`
                }))}
                value={selection.data_model_ids}
                onChange={(data_model_ids: string[]) =>
                  setSelection((current) => ({ ...current, data_model_ids }))
                }
              />
            </Form.Item>
            <Form.Item label={t('theme_presets')}>
              <Select
                aria-label={t('theme_presets')}
                mode="multiple"
                optionFilterProp="label"
                loading={catalog.isLoading}
                options={catalog.data?.theme_presets.map((item) => ({
                  value: item.id,
                  label: item.name
                }))}
                value={selection.theme_preset_ids}
                onChange={(theme_preset_ids: string[]) =>
                  setSelection((current) => ({ ...current, theme_preset_ids }))
                }
              />
            </Form.Item>
            <Form.Item label={t('mcp_instances')}>
              <Select
                aria-label={t('mcp_instances')}
                mode="multiple"
                optionFilterProp="label"
                loading={catalog.isLoading}
                options={catalog.data?.mcp_instances.map((item) => ({
                  value: item.id,
                  label: item.name
                }))}
                value={selection.mcp_instance_ids}
                onChange={(mcp_instance_ids: string[]) =>
                  setSelection((current) => ({ ...current, mcp_instance_ids }))
                }
              />
            </Form.Item>
            <Form.Item
              label={t('translation_entries')}
              extra={t('translation_selection_notice')}
            >
              <Select
                aria-label={t('translation_entries')}
                mode="multiple"
                optionFilterProp="label"
                loading={catalog.isLoading}
                options={catalog.data?.i18n_entries.map((item) => ({
                  value: item.key,
                  label: item.key
                }))}
                value={selection.i18n_keys}
                onChange={(i18n_keys: string[]) =>
                  setSelection((current) => ({ ...current, i18n_keys }))
                }
              />
            </Form.Item>
          </Form>
        </div>
      </Modal>
    </>
  );
}
