import { seedAccessFixture } from '../../../../../test/fixtures/console-access';
import {
  ApiClientError,
  type PortableTemplatePreview
} from '@1flowbase/api-client';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App } from 'antd';
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';

const api = vi.hoisted(() => ({
  getSystemTemplateCatalog: vi.fn(),
  exportSystemTemplateArchive: vi.fn(),
  downloadSystemTemplate: vi.fn(),
  previewSystemTemplate: vi.fn(),
  installSystemTemplate: vi.fn()
}));
vi.mock('@1flowbase/api-client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@1flowbase/api-client')>()),
  ...api
}));
import { appI18n } from '../../../../../shared/i18n/app-i18n';
import { useAuthStore } from '../../../../../state/auth-store';
import { useState } from 'react';
import { SystemTemplateDialog } from '../SystemTemplateDialog';

const reference = {
  catalog_id: 'applications-demo:taichuy/wiki',
  release_version: 1
};
const body = {
  schema_version: '1flowbase.portable-template/v1',
  pages: [],
  applications: [],
  data_models: [],
  plugins: []
};
function Harness() {
  const [dialog, setDialog] = useState<{
    mode: 'import' | 'export';
    file?: File;
    key: number;
  }>();
  return (
    <>
      <button onClick={() => setDialog({ mode: 'export', key: Date.now() })}>
        Export template
      </button>
      <input
        type="file"
        onChange={(event) =>
          setDialog({
            mode: 'import',
            file: event.target.files?.[0],
            key: Date.now()
          })
        }
      />
      {dialog && (
        <SystemTemplateDialog
          key={dialog.key}
          mode={dialog.mode}
          file={dialog.file}
          onClose={() => setDialog(undefined)}
        />
      )}
    </>
  );
}
function setup() {
  return render(
    <App>
      <QueryClientProvider
        client={
          new QueryClient({
            defaultOptions: {
              queries: { retry: false },
              mutations: { retry: false }
            }
          })
        }
      >
        <Harness />
      </QueryClientProvider>
    </App>
  );
}
function jsonFile(
  name: string,
  contents: string,
  read = () => Promise.resolve(contents)
) {
  const file = new File([contents], name, {
    type: 'application/json'
  });
  Object.defineProperty(file, 'text', { value: read });
  return file;
}
function upload(container: HTMLElement, contents = JSON.stringify(body)) {
  const file = jsonFile('template.json', contents);
  fireEvent.change(container.querySelector('input[type="file"]')!, {
    target: { files: [file] }
  });
}
const templateImportGrants = [
  'system_templates.preview',
  'system_templates.install'
];

const validPreview: PortableTemplatePreview = {
  valid: true,
  counts: {
    pages: 1,
    applications: 1,
    data_models: 2,
    mcp_instances: 0,
    theme_presets: 0,
    i18n_entries: 0
  },
  failures: [],
  warnings: [],
  dependencies: [],
  effects: [],
  mcp_shared_tool_impacts: []
};

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<T>((fulfill, fail) => {
    resolve = fulfill;
    reject = fail;
  });
  return { promise, resolve, reject };
}

function renderImportFile(file: File) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } }
  });
  const onClose = vi.fn();
  const view = (selectedFile: File) => (
    <App>
      <QueryClientProvider client={client}>
        <SystemTemplateDialog
          mode="import"
          file={selectedFile}
          onClose={onClose}
        />
      </QueryClientProvider>
    </App>
  );
  const { rerender } = render(view(file));
  // Keep both the dialog and its mutation observers mounted across selection changes.
  return { client, replaceFile: (nextFile: File) => rerender(view(nextFile)) };
}

function selectedArchive() {
  return new File([new Uint8Array([80, 75, 3, 4, 0, 255])], 'selected.zip', {
    type: 'application/zip'
  });
}

async function expectSelectedArchiveInstalled() {
  expect(screen.getByText('selected.zip')).toBeInTheDocument();
  expect(screen.queryByText('old.json')).not.toBeInTheDocument();
  expect(api.installSystemTemplate).not.toHaveBeenCalled();
  api.installSystemTemplate.mockResolvedValue({
    complete: true,
    created: [],
    updated: [],
    skipped: [],
    id_map: {},
    failures: []
  });
  const install = screen.getByRole('button', { name: 'Install template' });
  expect(install).toBeEnabled();
  fireEvent.click(install);
  expect(await screen.findByText('Template installed')).toBeInTheDocument();
  expect(api.installSystemTemplate.mock.calls).toEqual([
    [{ archive_base64: 'UEsDBAD/' }, 'csrf-token']
  ]);
}

describe('portable template flow', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });
  beforeEach(async () => {
    Object.values(api).forEach((mock) => mock.mockReset());
    await appI18n.changeLanguage('en_US');
    setOperations([]);
    api.downloadSystemTemplate.mockResolvedValue(body);
    api.getSystemTemplateCatalog.mockResolvedValue({
      pages: [],
      applications: [],
      data_models: [],
      theme_presets: [],
      i18n_entries: [],
      mcp_instances: []
    });
    api.previewSystemTemplate.mockResolvedValue(validPreview);
  });
  test('clears a failed file read when a new template is selected in the same dialog', async () => {
    setOperations([...templateImportGrants, 'system_templates.download']);
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } }
    });
    const invalid = new File(['bad'], 'invalid.json');
    Object.defineProperty(invalid, 'text', {
      value: () => Promise.reject(new Error('unreadable'))
    });
    const onClose = vi.fn();
    const wrap = (
      file?: File,
      template?: { name: string; body: typeof reference }
    ) => (
      <App>
        <QueryClientProvider client={client}>
          <SystemTemplateDialog
            mode="import"
            file={file}
            template={template}
            onClose={onClose}
          />
        </QueryClientProvider>
      </App>
    );
    const { rerender, unmount } = render(wrap(invalid));
    const error = appI18n.t('invalid_file', { ns: 'settingsSystemTemplates' });
    expect(await screen.findByText(error)).toBeInTheDocument();
    rerender(wrap(undefined, { name: 'next.json', body: reference }));
    await waitFor(() =>
      expect(screen.queryByText(error)).not.toBeInTheDocument()
    );
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Confirm installation' })
      ).toBeEnabled()
    );
    unmount();
    client.clear();
  });

  test('cancels a pending read when switching to a preloaded template', async () => {
    setOperations([...templateImportGrants, 'system_templates.download']);
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } }
    });
    const pending = new File(['pending'], 'pending.json');
    Object.defineProperty(pending, 'text', {
      value: () => new Promise<string>(() => {})
    });
    const onClose = vi.fn();
    const wrap = (template?: { name: string; body: typeof reference }) => (
      <App>
        <QueryClientProvider client={client}>
          <SystemTemplateDialog
            mode="import"
            file={pending}
            template={template}
            onClose={onClose}
          />
        </QueryClientProvider>
      </App>
    );
    const { rerender, unmount } = render(wrap());
    expect(screen.getByText('pending.json')).toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: 'Install template' })
    ).not.toBeInTheDocument();
    expect(api.previewSystemTemplate).not.toHaveBeenCalled();
    rerender(wrap({ name: 'ready.json', body: reference }));
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Confirm installation' })
      ).toBeEnabled()
    );
    unmount();
    client.clear();
  });

  test.each(['resolves', 'rejects'] as const)(
    'keeps the replacement installable when the old file read %s late',
    async (outcome) => {
      setOperations(templateImportGrants);
      const pending = deferred<string>();
      const read = vi.fn(() => pending.promise);
      const old = jsonFile('old.json', JSON.stringify(body), read);
      const { replaceFile } = renderImportFile(old);
      expect(read).toHaveBeenCalledOnce();
      expect(api.previewSystemTemplate).not.toHaveBeenCalled();
      expect(screen.getByText('old.json')).toBeInTheDocument();
      expect(
        screen.queryByRole('button', { name: 'Install template' })
      ).not.toBeInTheDocument();

      replaceFile(selectedArchive());
      await waitFor(() =>
        expect(
          screen.getByRole('button', { name: 'Install template' })
        ).toBeEnabled()
      );
      await act(async () => {
        if (outcome === 'resolves') pending.resolve(JSON.stringify(body));
        else pending.reject(new Error('old file is unreadable'));
        await pending.promise.catch(() => {});
      });

      expect(api.previewSystemTemplate.mock.calls).toEqual([
        [{ archive_base64: 'UEsDBAD/' }, 'csrf-token']
      ]);
      expect(
        screen.queryByText(
          appI18n.t('invalid_file', { ns: 'settingsSystemTemplates' })
        )
      ).not.toBeInTheDocument();
      await expectSelectedArchiveInstalled();
    }
  );

  test('keeps the replacement preview when the old preview finishes last', async () => {
    setOperations(templateImportGrants);
    const pending = deferred<PortableTemplatePreview>();
    const oldPreview = {
      ...validPreview,
      valid: false,
      failures: ['Old package rejected']
    };
    api.previewSystemTemplate.mockReturnValueOnce(pending.promise);
    const old = jsonFile('old.json', JSON.stringify(body));
    const { client, replaceFile } = renderImportFile(old);
    await waitFor(() =>
      expect(api.previewSystemTemplate).toHaveBeenCalledWith(body, 'csrf-token')
    );
    const [oldRequest] = client.getMutationCache().getAll();
    expect(oldRequest.state.status).toBe('pending');
    expect(
      screen.getByRole('button', { name: 'Install template' })
    ).toBeDisabled();

    replaceFile(selectedArchive());
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Install template' })
      ).toBeEnabled()
    );
    await act(async () => {
      pending.resolve(oldPreview);
      await pending.promise;
    });
    // A must actually settle; do not pass on a negative assertion while it is pending.
    await waitFor(() => expect(oldRequest.state.data).toEqual(oldPreview));
    expect(screen.queryByText('Old package rejected')).not.toBeInTheDocument();
    expect(api.previewSystemTemplate.mock.calls).toEqual([
      [body, 'csrf-token'],
      [{ archive_base64: 'UEsDBAD/' }, 'csrf-token']
    ]);
    await expectSelectedArchiveInstalled();
  });

  test('export starts with no selected objects', async () => {
    setOperations(['system_templates.export']);
    setup();
    fireEvent.click(screen.getByRole('button', { name: 'Export template' }));
    expect(
      await screen.findByRole('button', { name: 'Download ZIP' })
    ).toBeDisabled();
    expect(api.exportSystemTemplateArchive).not.toHaveBeenCalled();
  });
  test('MCP instance alone can be selected for export', async () => {
    setOperations(['system_templates.catalog', 'system_templates.export']);
    api.getSystemTemplateCatalog.mockResolvedValue({
      pages: [],
      applications: [],
      data_models: [],
      theme_presets: [],
      i18n_entries: [],
      mcp_instances: [{ id: 'agent-tools', name: 'Agent tools' }]
    });
    setup();
    fireEvent.click(screen.getByRole('button', { name: 'Export template' }));
    const selector = await screen.findByRole('combobox', {
      name: 'MCP instances'
    });
    fireEvent.mouseDown(selector);
    fireEvent.click(await screen.findByText('Agent tools'));
    expect(screen.getByRole('button', { name: 'Download ZIP' })).toBeEnabled();
  });
  test.each([
    ['Translations', 'gateway.title', 'gateway.title', 'i18n_keys'],
    ['Theme presets', 'Ocean', 'ocean-id', 'theme_preset_ids']
  ])('exports %s without selecting other objects', async (label, option, id, field) => {
    setOperations(['system_templates.catalog', 'system_templates.export']);
    api.getSystemTemplateCatalog.mockResolvedValue({
      pages: [],
      applications: [],
      data_models: [],
      theme_presets: [{ id: 'ocean-id', name: 'Ocean', parent_id: null, code: null }],
      mcp_instances: [],
      i18n_entries: [{ key: 'gateway.title' }, { key: 'gateway.description' }]
    });
    // A rejected download keeps this test focused on the outgoing selection.
    api.exportSystemTemplateArchive.mockRejectedValue(new Error('offline'));
    setup();
    fireEvent.click(screen.getByRole('button', { name: 'Export template' }));
    fireEvent.mouseDown(
      await screen.findByRole('combobox', { name: label })
    );
    // Virtual Select mirrors the label in an accessibility-only option.
    // Click the rendered choice, not that duplicate text node.
    fireEvent.click(
      await screen.findByText(option, {
        selector: '.ant-select-item-option-content'
      })
    );
    fireEvent.click(screen.getByRole('button', { name: 'Download ZIP' }));
    await waitFor(() =>
      expect(api.exportSystemTemplateArchive).toHaveBeenCalledWith(
        {
          page_ids: [],
          application_ids: [],
          data_model_ids: [],
          theme_preset_ids: [],
          mcp_instance_ids: [],
          i18n_keys: [],
          [field]: [id]
        },
        'csrf-token'
      )
    );
  });
  test('preview explains preserved resources and install reports skipped resources without blocking eligible changes', async () => {
    setOperations(templateImportGrants);
    const skipped = [
      {
        kind: 'page',
        source_id: 'customized-page',
        target_id: 'customized-page',
        reason: 'user_modified'
      },
      {
        kind: 'application',
        source_id: 'legacy-app',
        target_id: 'legacy-app',
        reason: 'unknown_baseline'
      },
      {
        kind: 'data_model',
        source_id: 'deleted-model',
        target_id: null,
        reason: 'user_deleted'
      },
      {
        kind: 'page',
        source_id: 'pending-page',
        target_id: 'pending-page',
        reason: 'pending_write'
      }
    ];
    api.previewSystemTemplate.mockResolvedValue({
      valid: true,
      counts: {
        pages: 2,
        applications: 1,
        data_models: 1,
        mcp_instances: 0,
        theme_presets: 7,
        i18n_entries: 2
      },
      failures: [],
      warnings: [],
      dependencies: [],
      mcp_shared_tool_impacts: [],
      effects: [
        ...skipped.map((item) => ({ ...item, action: 'skip' })),
        {
          kind: 'page',
          source_id: 'new-page',
          target_id: null,
          action: 'create'
        }
      ]
    });
    api.installSystemTemplate.mockResolvedValue({
      complete: true,
      created: [{ kind: 'page', source_id: 'new-page', target_id: 'new-page' }],
      updated: [],
      skipped,
      id_map: {},
      failures: []
    });
    const { container } = setup();
    upload(container);
    expect(
      await screen.findByText('Local changes are preserved.')
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        'No template baseline is available; existing content is preserved.'
      )
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        'This resource was deleted locally and will not be recreated.'
      )
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        'A previous write has an unconfirmed outcome. This resource was skipped; check its state before retrying.'
      )
    ).toBeInTheDocument();
    expect(
      screen.getByText('Theme presets').parentElement
    ).toHaveTextContent('Theme presets7');
    expect(screen.queryByText('pending_write')).not.toBeInTheDocument();
    expect(screen.getAllByText('Skip and preserve')).toHaveLength(4);
    expect(screen.queryByText('user_modified')).not.toBeInTheDocument();
    const install = screen.getByRole('button', { name: 'Install template' });
    expect(install).toBeEnabled();
    fireEvent.click(install);
    expect(await screen.findByText('Template installed')).toBeInTheDocument();
    expect(
      screen.getByText(
        'Resources preserved and skipped: 4. Other eligible resources were processed.'
      )
    ).toBeInTheDocument();
    expect(screen.getAllByText('Local changes are preserved.')).toHaveLength(2);
    expect(screen.getAllByText('new-page').length).toBeGreaterThan(1);
    expect(api.installSystemTemplate).toHaveBeenCalledWith(body, 'csrf-token');
  });
  test('imports a v2 JSON package without dropping translations or changing the version', async () => {
    setOperations(templateImportGrants);
    const translatedBody = {
      ...body,
      schema_version: '1flowbase.portable-template/v2',
      i18n_entries: [
        { key: 'gateway.title', locale: 'en_US', translation: 'Gateway' },
        { key: 'gateway.title', locale: 'zh_Hans', translation: '网关' }
      ]
    };
    api.installSystemTemplate.mockResolvedValue({
      complete: true,
      created: [],
      updated: [],
      skipped: [],
      id_map: {},
      failures: []
    });
    const { container } = setup();
    upload(container, JSON.stringify(translatedBody));
    await waitFor(() =>
      expect(api.previewSystemTemplate).toHaveBeenCalledWith(
        translatedBody,
        'csrf-token'
      )
    );
    const install = await screen.findByRole('button', {
      name: 'Install template'
    });
    await waitFor(() => expect(install).toBeEnabled());
    fireEvent.click(install);
    await waitFor(() =>
      expect(api.installSystemTemplate).toHaveBeenCalledWith(
        translatedBody,
        'csrf-token'
      )
    );
  });
  test('server rejection prevents installation and replacing the file clears stale preview', async () => {
    setOperations(templateImportGrants);
    api.previewSystemTemplate.mockResolvedValue({
      valid: false,
      counts: {
        pages: 0,
        applications: 0,
        data_models: 0,
        mcp_instances: 0,
        theme_presets: 0,
        i18n_entries: 0
      },
      failures: ['Route already exists', 'Route already exists'],
      warnings: ['Duplicate route warning', 'Duplicate route warning'],
      dependencies: [],
      effects: [],
      mcp_shared_tool_impacts: []
    });
    const { replaceFile } = renderImportFile(
      jsonFile('initial.json', JSON.stringify(body))
    );
    expect(await screen.findAllByText('Route already exists')).toHaveLength(2);
    expect(screen.getAllByText('Duplicate route warning')).toHaveLength(2);
    expect(
      screen.getByRole('button', { name: 'Install template' })
    ).toBeDisabled();
    replaceFile(jsonFile('invalid.json', 'not json'));
    expect(
      await screen.findByText(
        'Could not read this template file. Choose a ZIP archive or a legacy JSON file.'
      )
    ).toBeInTheDocument();
    expect(screen.queryAllByText('Route already exists')).toHaveLength(0);
    expect(screen.queryAllByText('Duplicate route warning')).toHaveLength(0);
    expect(api.installSystemTemplate).not.toHaveBeenCalled();
  });
  test('installs the complete previewed package and preserves honest partial outcome', async () => {
    setOperations(templateImportGrants);
    api.installSystemTemplate.mockResolvedValue({
      complete: false,
      updated: [],
      created: [
        {
          kind: 'data_model',
          source_id: 'source-model',
          target_id: 'target-model'
        }
      ],
      skipped: [],
      id_map: { 'source-model': 'target-model' },
      failures: ['Application publish failed', 'Application publish failed']
    });
    const { replaceFile } = renderImportFile(
      jsonFile('initial.json', JSON.stringify(body))
    );
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Install template' })
      ).toBeEnabled()
    );
    expect(api.previewSystemTemplate).toHaveBeenCalledWith(body, 'csrf-token');
    fireEvent.click(screen.getByRole('button', { name: 'Install template' }));
    expect(
      await screen.findByText('Template installation incomplete')
    ).toBeInTheDocument();
    expect(screen.getAllByText('target-model').length).toBeGreaterThan(0);
    expect(screen.getAllByText('Application publish failed')).toHaveLength(2);
    expect(api.installSystemTemplate).toHaveBeenCalledWith(body, 'csrf-token');
    expect(
      screen.getByRole('button', { name: 'Install template' })
    ).toBeDisabled();
    replaceFile(selectedArchive());
    await waitFor(() => expect(screen.getByRole('button', { name: 'Install template' })).toBeEnabled());
    expect(screen.getByText('selected.zip')).toBeInTheDocument();
    expect(screen.queryByText('target-model')).not.toBeInTheDocument();
    expect(screen.queryAllByText('Application publish failed')).toHaveLength(0);
    expect(api.installSystemTemplate).toHaveBeenCalledOnce();
  });
  test('downloads the ZIP bytes and filename returned by archive export', async () => {
    setOperations(['system_templates.catalog', 'system_templates.export']);
    api.getSystemTemplateCatalog.mockResolvedValue({
      pages: [],
      applications: [],
      data_models: [],
      theme_presets: [],
      i18n_entries: [],
      mcp_instances: [{ id: 'agent-tools', name: 'Agent tools' }]
    });
    api.exportSystemTemplateArchive.mockResolvedValue({
      archive_base64: 'UEsDBAD/',
      file_name: 'selected-template.zip'
    });
    const createUrl = vi
      .fn<(blob: Blob) => string>()
      .mockReturnValue('blob:template-archive');
    Object.defineProperty(URL, 'createObjectURL', {
      configurable: true,
      writable: true,
      value: createUrl
    });
    Object.defineProperty(URL, 'revokeObjectURL', {
      configurable: true,
      writable: true,
      value: vi.fn()
    });
    const click = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(() => {});
    setup();
    fireEvent.click(screen.getByRole('button', { name: 'Export template' }));
    fireEvent.mouseDown(
      await screen.findByRole('combobox', { name: 'MCP instances' })
    );
    fireEvent.click(await screen.findByText('Agent tools'));
    fireEvent.click(screen.getByRole('button', { name: 'Download ZIP' }));
    await waitFor(() => expect(click).toHaveBeenCalledOnce());
    expect(api.exportSystemTemplateArchive).toHaveBeenCalledWith(
      {
        page_ids: [],
        application_ids: [],
        data_model_ids: [],
        theme_preset_ids: [],
        mcp_instance_ids: ['agent-tools'],
        i18n_keys: []
      },
      'csrf-token'
    );
    const blob = createUrl.mock.calls[0][0] as Blob;
    expect(blob.type).toBe('application/zip');
    const bytes = await new Promise<ArrayBuffer>((resolve) => {
      const reader = new FileReader();
      reader.onload = () => resolve(reader.result as ArrayBuffer);
      reader.readAsArrayBuffer(blob);
    });
    expect(Array.from(new Uint8Array(bytes))).toEqual([80, 75, 3, 4, 0, 255]);
    const anchor = click.mock.contexts[0] as HTMLAnchorElement;
    expect(anchor.download).toBe('selected-template.zip');
    expect(anchor.href).toBe('blob:template-archive');
  });
  test('previews and installs a ZIP using the same opaque archive bytes', async () => {
    setOperations(templateImportGrants);
    api.installSystemTemplate.mockResolvedValue({
      complete: true,
      created: [],
      updated: [],
      skipped: [],
      id_map: {},
      failures: []
    });
    const { container } = setup();
    const file = new File(
      [new Uint8Array([80, 75, 3, 4, 0, 255])],
      'template.ZIP',
      { type: 'application/zip' }
    );
    fireEvent.change(container.querySelector('input[type="file"]')!, {
      target: { files: [file] }
    });
    await waitFor(() =>
      expect(api.previewSystemTemplate).toHaveBeenCalledWith(
        { archive_base64: 'UEsDBAD/' },
        'csrf-token'
      )
    );
    const install = await screen.findByRole('button', {
      name: 'Install template'
    });
    await waitFor(() => expect(install).toBeEnabled());
    fireEvent.click(install);
    expect(await screen.findByText('Template installed')).toBeInTheDocument();
    expect(api.installSystemTemplate).toHaveBeenCalledWith(
      { archive_base64: 'UEsDBAD/' },
      'csrf-token'
    );
  });
  test('archive validation failure never enables installation', async () => {
    setOperations(templateImportGrants);
    api.previewSystemTemplate.mockRejectedValue(
      new Error('archive digest mismatch')
    );
    const { container } = setup();
    const file = new File(['tampered archive'], 'template.zip', {
      type: 'application/zip'
    });
    fireEvent.change(container.querySelector('input[type="file"]')!, {
      target: { files: [file] }
    });
    expect(
      await screen.findByText(
        'Template preview failed. Clear this file and import it again.'
      )
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Install template' })
    ).toBeDisabled();
    expect(api.installSystemTemplate).not.toHaveBeenCalled();
  });
  test('preview permission reads an imported template without allowing installation', async () => {
    setOperations(['system_templates.preview']);
    const { container } = setup();
    upload(container);
    const install = await screen.findByRole('button', { name: 'Install template' });
    await waitFor(() => expect(api.previewSystemTemplate).toHaveBeenCalledWith(body, 'csrf-token'));
    expect(install).toBeDisabled();
    fireEvent.click(install);
    expect(api.installSystemTemplate).not.toHaveBeenCalled();
  });

  test('the install grant enables installation independently of backup permissions', async () => {
    setOperations(['system_templates.preview', 'system_templates.install']);
    api.installSystemTemplate.mockResolvedValue({ complete: true, created: [], updated: [], skipped: [], failures: [], id_map: {} });
    const { container } = setup();
    upload(container);
    const install = await screen.findByRole('button', { name: 'Install template' });
    await waitFor(() => expect(install).toBeEnabled());
    fireEvent.click(install);
    await waitFor(() => expect(api.installSystemTemplate).toHaveBeenCalledWith(body, 'csrf-token'));
  });

  test('translates portable_template conflict codes, resolves readable names, and collapses reference_map', async () => {
    setOperations(templateImportGrants);
    const richBody = {
      schema_version: '1flowbase.portable-template/v2',
      pages: [{ id: 'page-uuid-1', name: 'Wiki Home', slug: 'wiki' }],
      applications: [],
      data_models: [
        { id: 'model-uuid-1', name: 'Wiki Nodes', code: 'wiki_nodes' },
        { id: 'model-uuid-2', name: 'Wiki Tags', code: 'wiki_tags' }
      ],
      plugins: []
    };
    api.previewSystemTemplate.mockResolvedValue({
      valid: false,
      counts: {
        pages: 1,
        applications: 0,
        data_models: 2,
        mcp_instances: 0,
        theme_presets: 0,
        i18n_entries: 0
      },
      failures: [
        'portable_template_model_code_conflict:wiki_nodes',
        'portable_template_model_code_conflict:wiki_tags'
      ],
      warnings: [],
      dependencies: [],
      mcp_shared_tool_impacts: [],
      effects: [
        {
          kind: 'data_model',
          source_id: 'model-uuid-1',
          target_id: null,
          action: 'create'
        },
        {
          kind: 'data_model',
          source_id: 'model-uuid-2',
          target_id: null,
          action: 'create'
        },
        {
          kind: 'page',
          source_id: 'page-uuid-1',
          target_id: null,
          action: 'create'
        }
      ]
    });
    const { container } = setup();
    upload(container, JSON.stringify(richBody));
    expect(
      await screen.findByText(
        'Existing data model(s) wiki_nodes, wiki_tags have an incompatible structure or are built-in and cannot be overwritten.'
      )
    ).toBeInTheDocument();
    expect(
      screen.queryByText(/portable_template_model_code_conflict/)
    ).not.toBeInTheDocument();
    expect(screen.getByText('Wiki Nodes')).toBeInTheDocument();
    expect(screen.getByText('Wiki Tags')).toBeInTheDocument();
    expect(screen.getByText('Wiki Home')).toBeInTheDocument();
    expect(screen.getAllByText('Conflict')).toHaveLength(2);
    expect(screen.queryByText('Reason')).not.toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Install template' })
    ).toBeDisabled();
  });

  test('surfaces actionable download error messages for network and forbidden ApiClientError', async () => {
    setOperations([...templateImportGrants, 'system_templates.download']);
    api.downloadSystemTemplate.mockRejectedValueOnce(
      new ApiClientError({
        status: 502,
        code: 'extension_artifact_network_unavailable',
        message: 'upstream unreachable'
      })
    );
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } }
    });
    const { rerender } = render(
      <App>
        <QueryClientProvider client={client}>
          <SystemTemplateDialog
            mode="import"
            template={{ name: '@taichuy/wiki', body: reference }}
            onClose={() => {}}
          />
        </QueryClientProvider>
      </App>
    );
    expect(
      await screen.findByText(
        'Could not reach the official template catalog. Check server network or proxy settings and try again.'
      )
    ).toBeInTheDocument();

    api.downloadSystemTemplate.mockRejectedValueOnce(
      new ApiClientError({
        status: 403,
        code: 'forbidden',
        message: 'forbidden'
      })
    );
    rerender(
      <App>
        <QueryClientProvider client={client}>
          <SystemTemplateDialog
            mode="import"
            template={{
              name: '@taichuy/wiki-2',
              body: { catalog_id: 'applications-demo:taichuy/wiki', release_version: 2 }
            }}
            onClose={() => {}}
          />
        </QueryClientProvider>
      </App>
    );
    expect(
      await screen.findByText(
        'Template download permission is required. Ask an administrator to grant extension center template access.'
      )
    ).toBeInTheDocument();
  });

  test('keeps reference_map collapsed until expanded and displays compatible_existing skip reason', async () => {
    setOperations(templateImportGrants);
    api.previewSystemTemplate.mockResolvedValue({
      valid: true,
      counts: {
        pages: 0,
        applications: 0,
        data_models: 1,
        mcp_instances: 0,
        theme_presets: 0,
        i18n_entries: 0
      },
      failures: [],
      warnings: [],
      dependencies: [],
      mcp_shared_tool_impacts: [],
      effects: [
        {
          kind: 'data_model',
          source_id: 'src-model',
          target_id: 'dst-model',
          action: 'skip',
          reason: 'compatible_existing'
        }
      ]
    });
    api.installSystemTemplate.mockResolvedValue({
      complete: true,
      created: [],
      updated: [],
      skipped: [
        {
          kind: 'data_model',
          source_id: 'src-model',
          target_id: 'dst-model',
          reason: 'compatible_existing'
        }
      ],
      id_map: { 'src-model-map': 'dst-model-map' },
      failures: []
    });
    const { container } = setup();
    upload(container);
    expect(
      await screen.findByText(
        'Compatible existing data model is preserved and bound for references.'
      )
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Install template' }));
    expect(await screen.findByText('Template installed')).toBeInTheDocument();
    expect(screen.queryByText('src-model-map')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Reference ID mapping/ }));
    expect(screen.getByText('src-model-map')).toBeInTheDocument();
    expect(screen.getByText('dst-model-map')).toBeInTheDocument();
  });

});

function setOperations(permissions: readonly string[]) {
  useAuthStore.getState().setAuthenticated({
    csrfToken: 'csrf-token',
    actor: { id: 'member', account: 'member', effective_display_role: 'member', current_workspace_id: 'workspace-1' },
    me: { id: 'member', account: 'member', email: '', phone: null, nickname: '', name: '', avatar_url: null, introduction: '', effective_display_role: 'member', policy_fingerprint: 'fixture-policy' }
  });
  seedAccessFixture(permissions);
}
