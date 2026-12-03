import { NumberedPaginationBar } from '../../../../shared/ui/data-table/NumberedPaginationBar';
import type { ConsoleFrontstageInterfaceCapabilitySummary } from '@1flowbase/api-client';
import {
  Alert,
  Button,
  Divider,
  Empty,
  Input,
  InputNumber,
  Select,
  Space,
  Table,
  Tag,
  Typography,
  App
} from 'antd';
import type { ReactNode } from 'react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';

import type { BlockStudioSection } from '../../../../shared/code-block/BlockStudioWorkspace';
import { i18nText } from '../../../../shared/i18n/text';
import { fetchFrontstageInterfaceCapability } from '../../api/interface-capabilities';
import { useFrontstageInterfaceCapabilities } from '../../hooks/use-frontstage-interface-capabilities';
import type { FrontstageJsxEditorProjection } from '../../lib/jsx-studio/editor-projection';
import { generateFrontstageInterfaceSource } from '../../lib/jsx-studio/openapi-codegen';
import type { FrontstageJsxInsertion } from '../../lib/jsx-studio/source-insertion';
import type { FrontstageBlockInstance } from '../../lib/page-document';
import type { FrontstageBlockHeightMode } from '../../lib/page-document';
import { BlockSchemaTreePanel } from '../block-schema-tree/BlockSchemaTreePanel';
import type { FrontstageBlockDeletedEvent } from './block-tabs/types';
import { JsxStudioComponentsPanel } from './JsxStudioComponentsPanel';
import { JsxStudioConfigurationPanel } from './JsxStudioConfigurationPanel';

export type FrontstageJsxStudioSection = BlockStudioSection;

export interface JsxStudioContextVariable {
  group?: 'configuration' | 'runtime';
  label: string;
  member_path: string;
  schema: Record<string, unknown>;
}

const INTERFACE_FILTER_POPUP_STYLES = {
  popup: { root: { zIndex: 1400 } }
};
export function JsxStudioResourcePanel({
  block,
  codeSource,
  currentBlockId,
  pageBlocks,
  pageId,
  tabId,
  blockCreateDefaults,
  workspaceId,
  onInsertCode,
  onDeletedBlock,
  onOpenBlock,
  onSaveBlock,
  onSaveBlockTitle,
  projection: _projection,
  runPanel,
  configurationPanel,
  contextVariables,
  interfacePathPrefixes,
  section
}: {
  block: FrontstageBlockInstance;
  codeSource: string;
  currentBlockId?: string;
  pageBlocks: readonly FrontstageBlockInstance[];
  pageId?: string;
  tabId?: string | null;
  blockCreateDefaults?: {
    source_code: string;
    runtime_descriptor: unknown;
  };
  workspaceId: string;
  onInsertCode: (insertion: FrontstageJsxInsertion) => void;
  onDeletedBlock?: (event: FrontstageBlockDeletedEvent) => void;
  onOpenBlock?: (blockId: string) => void;
  onSaveBlock: (block: FrontstageBlockInstance) => Promise<boolean | void>;
  onSaveBlockTitle?: (blockId: string, title: string) => Promise<boolean>;
  projection: FrontstageJsxEditorProjection;
  runPanel?: ReactNode;
  configurationPanel?: ReactNode;
  contextVariables?: readonly JsxStudioContextVariable[] | null;
  interfacePathPrefixes?: readonly string[];
  section: Exclude<FrontstageJsxStudioSection, 'code' | 'templates'>;
}) {
  if (section === 'interfaces') {
    return (
      <InterfaceConnectorPanel
        blockId={currentBlockId ?? block.id}
        codeSource={codeSource}
        pageId={pageId}
        pathPrefixes={interfacePathPrefixes}
        workspaceId={workspaceId}
        onInsertCode={onInsertCode}
      />
    );
  }

  if (section === 'variables') {
    return (
      <VariablesPanel
        block={block}
        pageBlocks={pageBlocks}
        onInsertCode={onInsertCode}
        onSaveBlock={onSaveBlock}
        contextVariables={contextVariables}
      />
    );
  }

  if (section === 'block-tree' && onOpenBlock && pageId && tabId) {
    return (
      <BlockSchemaTreePanel
        currentBlockId={currentBlockId ?? block.id}
        pageId={pageId}
        tabId={tabId}
        blockCreateDefaults={blockCreateDefaults}
        workspaceId={workspaceId}
        onDeletedBlock={onDeletedBlock}
        onOpenBlock={onOpenBlock}
      />
    );
  }

  if (section === 'components') {
    return (
      <JsxStudioComponentsPanel
        onInsertCode={onInsertCode}
        workspaceId={workspaceId}
      />
    );
  }

  if (section === 'configuration') {
    return (
      configurationPanel ?? (
        <ConfigurationPanel
          block={block}
          onSaveBlock={onSaveBlock}
          onSaveBlockTitle={onSaveBlockTitle}
        />
      )
    );
  }

  return (
    runPanel ?? (
      <Empty
        image={Empty.PRESENTED_IMAGE_SIMPLE}
        description={i18nText('frontstage', 'auto.no_run_preview')}
      />
    )
  );
}

function InterfaceConnectorPanel({
  blockId,
  codeSource,
  pageId,
  pathPrefixes,
  workspaceId,
  onInsertCode
}: {
  blockId: string;
  codeSource: string;
  pageId?: string;
  pathPrefixes?: readonly string[];
  workspaceId: string;
  onInsertCode: (insertion: FrontstageJsxInsertion) => void;
}) {
  const { message } = App.useApp();
  const pageSize = 10;
  const pending = useRef<{ interfaceId: string } | null>(null);
  const [inserting, setInserting] = useState(false);
  const insertionTarget = useRef({ codeSource, onInsertCode });
  const insertionOwner = useRef<string | undefined>(undefined);
  const [selectedOperationId, setSelectedOperationId] = useState<string>();
  const [pathInput, setPathInput] = useState('');
  const [{ pathQuery, adapterId, method, offset }, setSearch] = useState<{
    pathQuery: string;
    adapterId?: string;
    method?: string;
    offset: number;
  }>({ pathQuery: '', offset: 0 });
  const capabilityPage = useFrontstageInterfaceCapabilities(workspaceId, {
    path_prefixes:
      pathPrefixes && pathPrefixes.length > 0 ? [...pathPrefixes] : undefined,
    path_query: pathQuery || undefined,
    adapter_id: adapterId,
    method,
    offset,
    limit: pageSize
  });
  const interfaceCapabilities = capabilityPage.data.items;

  useEffect(() => {
    const timeout = window.setTimeout(() => {
      const pathQuery = pathInput.trim();
      setSearch((search) =>
        search.pathQuery === pathQuery && search.offset === 0
          ? search
          : { ...search, pathQuery, offset: 0 }
      );
    }, 300);
    return () => window.clearTimeout(timeout);
  }, [pathInput]);

  const visibleSelection = interfaceCapabilities.some(
    (operation) => operation.interface_id === selectedOperationId
  ) ? selectedOperationId : undefined;

  const owner = JSON.stringify([workspaceId, pageId, blockId, visibleSelection]);
  useLayoutEffect(() => {
    if (insertionOwner.current !== owner) {
      insertionOwner.current = owner;
      if (pending.current) {
        pending.current = null;
        setInserting(false);
      }
    }
    insertionTarget.current = { codeSource, onInsertCode };
  }, [codeSource, onInsertCode, owner]);

  useLayoutEffect(() => () => { pending.current = null; }, []);

  useEffect(() => {
    if (selectedOperationId !== visibleSelection) {
      setSelectedOperationId(undefined);
    }
  }, [selectedOperationId, visibleSelection]);

  function selectOperation(interfaceId: string | undefined) {
    if (interfaceId !== visibleSelection && pending.current) {
      pending.current = null;
      setInserting(false);
    }
    setSelectedOperationId(interfaceId);
  }

  async function insertCapability() {
    if (!visibleSelection || pending.current) return;
    const request = { interfaceId: visibleSelection };
    pending.current = request;
    setInserting(true);
    try {
      const operation = await fetchFrontstageInterfaceCapability(
        workspaceId,
        request.interfaceId
      );
      if (pending.current !== request) return;
      const target = insertionTarget.current;
      const generated = generateFrontstageInterfaceSource(
        operation,
        target.codeSource
      );
      target.onInsertCode({ kind: 'source', ...generated });
      setSelectedOperationId(undefined);
      void message.success(
        i18nText('frontstage', 'auto.interface_code_inserted')
      );
    } catch {
      if (pending.current === request) {
        void message.error(
          i18nText('frontstage', 'auto.capability_catalog_load_failed')
        );
      }
    } finally {
      if (pending.current === request) {
        pending.current = null;
        setInserting(false);
      }
    }
  }

  return (
    <div className="frontstage-jsx-studio__resource-scroll">
      <ResourceHeading
        title={i18nText('frontstage', 'auto.interface_connector')}
        description={i18nText(
          'frontstage',
          'auto.interface_connector_description'
        )}
      />
      <section className="frontstage-jsx-studio__resource-section">
        <Input
          allowClear
          aria-label={i18nText('frontstage', 'auto.interface_path_search')}
          placeholder={i18nText('frontstage', 'auto.interface_path_search')}
          value={pathInput}
          onChange={(event) => setPathInput(event.target.value)}
        />
        <Space.Compact block>
          <Select
            allowClear
            aria-label={i18nText('frontstage', 'auto.interface_source')}
            placeholder={i18nText('frontstage', 'auto.all_interface_sources')}
            value={adapterId}
            options={capabilityPage.data.adapter_ids.map((value) => ({
              value,
              label:
                value === 'runtime_data_model'
                  ? i18nText('frontstage', 'auto.data_models')
                  : i18nText('frontstage', 'auto.console_api')
            }))}
            onChange={(value) =>
              setSearch((search) => ({
                ...search,
                adapterId: value,
                offset: 0
              }))
            }
            style={{ width: '60%' }}
            styles={INTERFACE_FILTER_POPUP_STYLES}
          />
          <Select
            allowClear
            aria-label={i18nText('frontstage', 'auto.method')}
            placeholder={i18nText('frontstage', 'auto.all_methods')}
            value={method}
            options={capabilityPage.data.methods.map((value) => ({
              value,
              label: value
            }))}
            onChange={(value) =>
              setSearch((search) => ({ ...search, method: value, offset: 0 }))
            }
            style={{ width: '40%' }}
            styles={INTERFACE_FILTER_POPUP_STYLES}
          />
        </Space.Compact>
        {capabilityPage.error ? (
          <Alert
            type="error"
            showIcon
            title={i18nText(
              'frontstage',
              'auto.capability_catalog_load_failed'
            )}
          />
        ) : null}
        <Button
          type="primary"
          disabled={!visibleSelection}
          loading={inserting}
          onClick={() => void insertCapability()}
        >
          {i18nText('frontstage', 'auto.insert_code')}
        </Button>
        <Table<ConsoleFrontstageInterfaceCapabilitySummary>
          rowKey="interface_id"
          size="small"
          loading={capabilityPage.loading}
          dataSource={interfaceCapabilities}
          columns={[
            {
              title: i18nText('frontstage', 'auto.method'),
              dataIndex: 'method',
              width: 82
            },
            {
              title: i18nText('frontstage', 'auto.path'),
              dataIndex: 'path',
              ellipsis: true
            }
          ]}
          locale={{
            emptyText: i18nText('frontstage', 'auto.no_data_capabilities')
          }}
          rowSelection={{
            type: 'radio',
            selectedRowKeys: visibleSelection ? [visibleSelection] : [],
            onChange: (keys) =>
              selectOperation(
                keys[0] === undefined ? undefined : String(keys[0])
              )
          }}
          onRow={(operation) => ({
            onClick: () => selectOperation(operation.interface_id)
          })}
          pagination={false}
        />
        <NumberedPaginationBar
          page={Math.floor(offset / pageSize) + 1}
          pageSize={pageSize}
          total={capabilityPage.data.total}
          size="small"
          onPageChange={(page) =>
            setSearch((search) => ({
              ...search,
              offset: (page - 1) * pageSize
            }))
          }
        />
      </section>
    </div>
  );
}

function VariablesPanel({
  block,
  contextVariables,
  pageBlocks,
  onInsertCode,
  onSaveBlock
}: {
  block: FrontstageBlockInstance;
  contextVariables?: readonly JsxStudioContextVariable[] | null;
  pageBlocks: readonly FrontstageBlockInstance[];
  onInsertCode: (insertion: FrontstageJsxInsertion) => void;
  onSaveBlock: (block: FrontstageBlockInstance) => Promise<boolean | void>;
}) {
  const [outputDraft, setOutputDraft] = useState<{
    name: string;
    type: 'string' | 'number' | 'boolean' | 'object';
  }>({ name: '', type: 'string' });
  const [inputDraft, setInputDraft] = useState<{
    name: string;
    sourceKey?: string;
    scope: 'tab' | 'page';
  }>({ name: '', scope: 'tab' });
  const [saving, setSaving] = useState(false);
  const ports = block.ports ?? { inputs: [], outputs: [] };
  const sources = pageBlocks.flatMap((candidate) =>
    candidate.id === block.id
      ? []
      : (candidate.ports?.outputs ?? []).map((output) => ({
          key: `${candidate.id}:${output.name}`,
          blockId: candidate.id,
          output
        }))
  );
  const savePorts = async (
    nextPorts: NonNullable<FrontstageBlockInstance['ports']>
  ) => {
    setSaving(true);
    try {
      await onSaveBlock({ ...block, ports: nextPorts });
    } finally {
      setSaving(false);
    }
  };
  const addOutput = () => {
    const name = normalizePortName(outputDraft.name);
    if (!name || ports.outputs.some((port) => port.name === name)) return;
    void savePorts({
      ...ports,
      outputs: [
        ...ports.outputs,
        { name, schema: { type: outputDraft.type } }
      ]
    });
    setOutputDraft((draft) => ({ ...draft, name: '' }));
  };
  const connectInput = () => {
    const name = normalizePortName(inputDraft.name);
    const source = sources.find((item) => item.key === inputDraft.sourceKey);
    if (!name || !source || ports.inputs.some((port) => port.name === name))
      return;
    void savePorts({
      ...ports,
      inputs: [
        ...ports.inputs,
        {
          name,
          schema: { ...source.output.schema },
          source: {
            block_id: source.blockId,
            output: source.output.name,
            scope: inputDraft.scope
          }
        }
      ]
    });
    setInputDraft((draft) => ({ ...draft, name: '' }));
  };

  if (contextVariables === null) {
    return (
      <div className="frontstage-jsx-studio__resource-scroll">
        <ResourceHeading
          title={i18nText('frontstage', 'auto.variables')}
          description={i18nText('frontstage', 'auto.variables_description')}
        />
        <Empty
          image={Empty.PRESENTED_IMAGE_SIMPLE}
          description={i18nText(
            'frontstage',
            'auto.variables_context_unavailable'
          )}
        />
      </div>
    );
  }

  const usesRegisteredContext = contextVariables !== undefined;
  const variables: readonly JsxStudioContextVariable[] = contextVariables ?? [
    {
      label: i18nText('frontstage', 'auto.current_user'),
      member_path: 'currentUser',
      schema: { type: 'object' }
    },
    {
      label: i18nText('frontstage', 'auto.workspace'),
      member_path: 'workspace',
      schema: { type: 'object' }
    },
    {
      label: i18nText('frontstage', 'auto.application'),
      member_path: 'application',
      schema: { type: 'object' }
    },
    {
      label: i18nText('frontstage', 'auto.page'),
      member_path: 'page',
      schema: { type: 'object' }
    },
    ...ports.inputs.map((port) => ({
      label: port.name,
      member_path: `inputs.${port.name}`,
      schema: port.schema
    })),
    {
      label: i18nText('frontstage', 'auto.params'),
      member_path: 'params',
      schema: { type: 'object' }
    },
    {
      label: i18nText('frontstage', 'auto.props'),
      member_path: 'props',
      schema: { type: 'object' }
    },
    {
      label: i18nText('frontstage', 'auto.state'),
      member_path: 'state',
      schema: { type: 'object' }
    },
    {
      label: i18nText('frontstage', 'auto.theme'),
      member_path: 'theme',
      schema: { type: 'object' }
    },
    {
      label: i18nText('frontstage', 'auto.user_interface'),
      member_path: 'ui',
      schema: { type: 'object' }
    }
  ];

  const renderVariablesTable = (
    tableVariables: readonly JsxStudioContextVariable[]
  ) => (
    <Table<JsxStudioContextVariable>
      className="frontstage-jsx-studio__variables-table"
      columns={[
        {
          title: i18nText('frontstage', 'auto.variable_label'),
          dataIndex: 'label',
          key: 'label',
          width: '28%'
        },
        {
          title: i18nText('frontstage', 'auto.variables'),
          key: 'reference',
          render: (_, variable) => (
            <Typography.Text
              className="frontstage-jsx-studio__variable-reference"
              code
            >
              {`ctx.${variable.member_path}`}
            </Typography.Text>
          )
        },
        {
          title: i18nText('frontstage', 'auto.operation'),
          key: 'action',
          align: 'right',
          width: 96,
          render: (_, variable) => (
            <Button
              size="small"
              onClick={() =>
                onInsertCode({
                  kind: 'context-reference',
                  memberPath: variable.member_path
                })
              }
            >
              {i18nText('frontstage', 'auto.insert_code')}
            </Button>
          )
        }
      ]}
      dataSource={tableVariables}
      pagination={false}
      rowKey="member_path"
      size="small"
    />
  );

  if (usesRegisteredContext) {
    const hasCompleteGroups = variables.every((variable) => variable.group);
    if (!hasCompleteGroups) {
      return (
        <div className="frontstage-jsx-studio__resource-scroll">
          <ResourceHeading
            title={i18nText('frontstage', 'auto.variables')}
            description={i18nText('frontstage', 'auto.variables_description')}
          />
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description={i18nText(
              'frontstage',
              'auto.variables_context_unavailable'
            )}
          />
        </div>
      );
    }
    const groups = [
      {
        key: 'configuration' as const,
        label: i18nText('frontstage', 'auto.configuration_variables')
      },
      {
        key: 'runtime' as const,
        label: i18nText('frontstage', 'auto.runtime_context')
      }
    ];
    return (
      <div className="frontstage-jsx-studio__resource-scroll">
        <ResourceHeading
          title={i18nText('frontstage', 'auto.variables')}
          description={i18nText('frontstage', 'auto.variables_description')}
        />
        {groups.map((group) => {
          const groupVariables = variables.filter(
            (variable) => variable.group === group.key
          );
          return groupVariables.length > 0 ? (
            <section
              aria-label={group.label}
              className="frontstage-jsx-studio__resource-section"
              key={group.key}
            >
              <Typography.Text strong>{group.label}</Typography.Text>
              {renderVariablesTable(groupVariables)}
            </section>
          ) : null;
        })}
      </div>
    );
  }

  return (
    <div className="frontstage-jsx-studio__resource-scroll">
      <ResourceHeading
        title={i18nText('frontstage', 'auto.variables')}
        description={i18nText('frontstage', 'auto.variables_description')}
      />
      {renderVariablesTable(variables)}
      <Divider />
      <Typography.Text strong>
        {i18nText('frontstage', 'auto.output_ports')}
      </Typography.Text>
      {ports.outputs.map((port) => (
        <div className="frontstage-jsx-studio__insert-row" key={port.name}>
          <Typography.Text code>{port.name}</Typography.Text>
          <Button
            danger
            size="small"
            disabled={saving}
            onClick={() =>
              void savePorts({
                ...ports,
                outputs: ports.outputs.filter((item) => item.name !== port.name)
              })
            }
          >
            {i18nText('frontstage', 'auto.delete')}
          </Button>
        </div>
      ))}
      <Space.Compact block>
        <Input
          aria-label={i18nText('frontstage', 'auto.output_ports')}
          value={outputDraft.name}
          onChange={(event) => {
            const name = event.target.value;
            setOutputDraft((draft) => ({ ...draft, name }));
          }}
        />
        <Select
          value={outputDraft.type}
          options={['string', 'number', 'boolean', 'object'].map((value) => ({
            value,
            label: value
          }))}
          onChange={(type: typeof outputDraft.type) =>
            setOutputDraft((draft) => ({ ...draft, type }))
          }
          style={{ width: 120 }}
        />
        <Button loading={saving} onClick={addOutput}>
          {i18nText('frontstage', 'auto.add_port')}
        </Button>
      </Space.Compact>
      <Divider />
      <Typography.Text strong>
        {i18nText('frontstage', 'auto.input_ports')}
      </Typography.Text>
      {ports.inputs.map((port) => (
        <div className="frontstage-jsx-studio__insert-row" key={port.name}>
          <Typography.Text code>{port.name}</Typography.Text>
          <Tag>{port.source?.scope ?? 'unbound'}</Tag>
          {port.source &&
          !sources.some(
            (source) =>
              source.blockId === port.source?.block_id &&
              source.output.name === port.source?.output
          ) ? (
            <Tag color="error">
              {i18nText('frontstage', 'auto.signal_source_missing')}
            </Tag>
          ) : null}
          <Button
            danger
            size="small"
            disabled={saving}
            onClick={() =>
              void savePorts({
                ...ports,
                inputs: ports.inputs.filter((item) => item.name !== port.name)
              })
            }
          >
            {i18nText('frontstage', 'auto.delete')}
          </Button>
        </div>
      ))}
      <Input
        aria-label={i18nText('frontstage', 'auto.input_ports')}
        value={inputDraft.name}
        onChange={(event) => {
          const name = event.target.value;
          setInputDraft((draft) => ({ ...draft, name }));
        }}
      />
      <Select
        value={inputDraft.sourceKey}
        options={sources.map((source) => ({
          value: source.key,
          label: `${source.blockId}.${source.output.name}`
        }))}
        onChange={(sourceKey: string | undefined) =>
          setInputDraft((draft) => ({ ...draft, sourceKey }))
        }
        style={{ width: '100%' }}
      />
      <Select
        value={inputDraft.scope}
        options={[
          { value: 'tab', label: i18nText('frontstage', 'auto.tab_scope') },
          { value: 'page', label: i18nText('frontstage', 'auto.page_scope') }
        ]}
        onChange={(scope: typeof inputDraft.scope) =>
          setInputDraft((draft) => ({ ...draft, scope }))
        }
        style={{ width: '100%' }}
      />
      <Button
        type="primary"
        loading={saving}
        disabled={!inputDraft.sourceKey}
        onClick={connectInput}
      >
        {i18nText('frontstage', 'auto.connect')}
      </Button>
    </div>
  );
}

function ConfigurationPanel({
  block,
  onSaveBlock,
  onSaveBlockTitle
}: {
  block: FrontstageBlockInstance;
  onSaveBlock: (block: FrontstageBlockInstance) => Promise<boolean | void>;
  onSaveBlockTitle?: (blockId: string, title: string) => Promise<boolean>;
}) {
  const { message } = App.useApp();
  const {
    id: blockId,
    title: savedTitle,
    props: { description: savedDescription },
    presentation: { heightMode: savedHeightMode, height: savedHeight }
  } = block;
  const [{ title, description, heightMode, fixedHeight }, setDraft] = useState(
    () => ({
      title: savedTitle ?? '',
      description: readString(savedDescription),
      heightMode: savedHeightMode,
      fixedHeight: savedHeight ?? 320
    })
  );
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setDraft({
      title: savedTitle ?? '',
      description: readString(savedDescription),
      heightMode: savedHeightMode,
      fixedHeight: savedHeight ?? 320
    });
  }, [blockId, savedTitle, savedDescription, savedHeightMode, savedHeight]);

  const saveConfiguration = async () => {
    const props = { ...block.props };
    assignOptionalString(props, 'description', description);
    setSaving(true);
    try {
      const titleSaved = onSaveBlockTitle
        ? await onSaveBlockTitle(block.id, title)
        : true;
      if (!titleSaved) return;
      const saved = await onSaveBlock({
        ...block,
        props,
        presentation: {
          heightMode,
          height: heightMode === 'fixed' ? fixedHeight : null
        }
      });
      if (saved !== false) {
        void message.success(
          i18nText('frontstage', 'auto.block_configuration_saved')
        );
      }
    } finally {
      setSaving(false);
    }
  };

  return (
    <JsxStudioConfigurationPanel
      items={[
        {
          key: 'title',
          label: i18nText('frontstage', 'auto.title'),
          children: (
            <Input
              aria-label={i18nText('frontstage', 'auto.title')}
              value={title}
              onChange={(event) => {
                const title = event.target.value;
                setDraft((draft) => ({ ...draft, title }));
              }}
            />
          )
        },
        {
          key: 'description',
          label: i18nText('frontstage', 'auto.description'),
          children: (
            <Input.TextArea
              aria-label={i18nText('frontstage', 'auto.description')}
              autoSize={{ minRows: 3, maxRows: 6 }}
              value={description}
              onChange={(event) => {
                const description = event.target.value;
                setDraft((draft) => ({ ...draft, description }));
              }}
            />
          )
        },
        {
          key: 'height-mode',
          label: i18nText('frontstage', 'auto.height_mode'),
          children: (
            <Select
              aria-label={i18nText('frontstage', 'auto.height_mode')}
              value={heightMode}
              options={[
                {
                  value: 'auto',
                  label: i18nText('frontstage', 'auto.auto_height')
                },
                {
                  value: 'fixed',
                  label: i18nText('frontstage', 'auto.fixed_height')
                }
              ]}
              onChange={(heightMode: FrontstageBlockHeightMode) =>
                setDraft((draft) => ({ ...draft, heightMode }))
              }
              style={{ width: '100%' }}
            />
          )
        },
        ...(heightMode === 'fixed'
          ? [
              {
                key: 'fixed-height',
                label: i18nText('frontstage', 'auto.fixed_height'),
                children: (
                  <InputNumber
                    aria-label={i18nText('frontstage', 'auto.fixed_height')}
                    min={120}
                    max={2400}
                    step={20}
                    value={fixedHeight}
                    onChange={(value) =>
                      setDraft((draft) => ({
                        ...draft,
                        fixedHeight: value ?? 320
                      }))
                    }
                    style={{ width: '100%' }}
                  />
                )
              }
            ]
          : []),
        {
          key: 'block-id',
          label: 'Block ID',
          children: (
            <Typography.Text copyable>
              {block.id}
            </Typography.Text>
          )
        },
        {
          key: 'code-ref',
          label: 'codeRef',
          children: (
            <Typography.Text copyable>
              {block.codeRef}
            </Typography.Text>
          )
        }
      ]}
      actions={
        <Button
          block
          type="primary"
          loading={saving}
          onClick={() => void saveConfiguration()}
        >
          {i18nText('frontstage', 'auto.save_configuration')}
        </Button>
      }
    />
  );
}

function ResourceHeading({
  description,
  title
}: {
  description: string;
  title: string;
}) {
  return (
    <Space orientation="vertical" size={2}>
      <Typography.Text strong>{title}</Typography.Text>
      <Typography.Text type="secondary">{description}</Typography.Text>
    </Space>
  );
}

function readString(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function normalizePortName(value: string): string | null {
  const name = value.trim();
  return /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(name) ? name : null;
}

function assignOptionalString(
  target: Record<string, unknown>,
  key: string,
  value: string
) {
  const normalized = value.trim();
  if (normalized) {
    target[key] = normalized;
  } else {
    delete target[key];
  }
}
