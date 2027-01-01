import type {
  ConsoleApplicationNodeContractField,
  ConsoleReferencedI18nMessage
} from '@1flowbase/api-client';
import type {
  FlowConditionGroupDocument,
  FlowNodeDocument,
  FlowVariableGroupDocument,
  IfElseBranchDocument
} from '@1flowbase/flow-schema';
import { DEFAULT_LLM_PROTOCOL_CONTEXT_REFERENCE } from '@1flowbase/flow-schema';
import {
  lazy,
  type ComponentType,
  type LazyExoticComponent,
  type ReactNode
} from 'react';
import { Cascader, Input, InputNumber, Select, Switch, Typography } from 'antd';

import type {
  SchemaFieldRenderer,
  SchemaFieldRendererProps
} from '../../../shared/schema-ui/v1/registry/create-renderer-registry';

import type { AgentFlowDataModelFieldOption } from '../api/data-model-options';
import type { VariableAssignmentValue } from '../components/bindings/VariableAssignmentField';
import type { TemplatedNamedBindingValue } from '../components/bindings/TemplatedNamedBindingsField';
import type {
  StartInputContractKind,
  StartInputSourceOption
} from '../components/detail/fields/StartInputFieldsField';
import {
  DATA_MODEL_QUERY_DEFAULT_VALUE,
  normalizeDataModelQueryBindingValue
} from '../lib/data-model-query-binding';
import {
  normalizePromptMessagesBinding,
  toPromptMessagesBinding
} from '../lib/llm-prompt-messages';
import { normalizeIfElseBranches } from '../lib/if-else-branches';
import {
  getLlmContextPolicy,
  getLlmExternalReasoningPolicy,
  getLlmProtocolContextReference
} from '../lib/llm-node-config';
import { HTTP_REQUEST_METHOD_OPTIONS } from '../lib/http-request/contract';
import { getNamedBindingExpression } from '../lib/named-binding-expressions';
import {
  encodeSelectorValue,
  decodeSelectorValue,
  toCascaderSelectorOptions,
  type FlowSelectorOption
} from '../lib/selector-options';
import type { AgentFlowConversationVariable } from '../lib/variables/conversation-variables';
import { codeOutputSelector } from '../lib/output-contract/code-output';
import { outputHasLlmContextSchema } from '../lib/output-contract/schema';
import { createTemplateSelectorToken } from '../lib/template-binding';
import { ensureApplicationNamespaces } from '../../../shared/i18n/app-i18n';
import { i18nText } from '../../../shared/i18n/text';

const lazyField = <TModule, K extends keyof TModule>(
  load: () => Promise<TModule>,
  name: K
  // The module key preserves each component's concrete props; `any` is only
  // the React component constraint required by React.lazy's generic.
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
): LazyExoticComponent<Extract<TModule[K], ComponentType<any>>> =>
  lazy(() =>
    load().then((module) => ({
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      default: module[name] as Extract<TModule[K], ComponentType<any>>
    }))
  );

const HttpRequestNetworkEgressField = lazyField(
  () =>
    import('../components/detail/fields/http-request/HttpRequestNetworkEgressField'),
  'HttpRequestNetworkEgressField'
);
const NotificationField = lazyField(
  () =>
    Promise.all([
      import('../components/detail/fields/notification/NotificationField'),
      ensureApplicationNamespaces(['notifications'])
    ]).then(([module]) => module),
  'NotificationField'
);
const ConditionGroupField = lazyField(
  () => import('../components/bindings/ConditionGroupField'),
  'ConditionGroupField'
);
const DataModelQueryField = lazyField(
  () => import('../components/bindings/DataModelQueryField'),
  'DataModelQueryField'
);
const IfElseBranchesField = lazyField(
  () => import('../components/bindings/IfElseBranchesField'),
  'IfElseBranchesField'
);
const NamedBindingsField = lazyField(
  () => import('../components/bindings/NamedBindingsField'),
  'NamedBindingsField'
);
const SelectorField = lazyField(
  () => import('../components/bindings/SelectorField'),
  'SelectorField'
);
const StateWriteField = lazyField(
  () => import('../components/bindings/StateWriteField'),
  'StateWriteField'
);
const TemplatedTextField = lazyField(
  () => import('../components/bindings/TemplatedTextField'),
  'TemplatedTextField'
);
const VariableGroupsField = lazyField(
  () => import('../components/bindings/VariableGroupsField'),
  'VariableGroupsField'
);
const VariableAssignmentField = lazyField(
  () => import('../components/bindings/VariableAssignmentField'),
  'VariableAssignmentField'
);
const TemplatedNamedBindingsField = lazyField(
  () => import('../components/bindings/TemplatedNamedBindingsField'),
  'TemplatedNamedBindingsField'
);
const OutputContractDefinitionField = lazyField(
  () =>
    import('../components/detail/fields/output-contract/OutputContractDefinitionField'),
  'OutputContractDefinitionField'
);
const CodeSourceField = lazyField(
  () => import('../components/detail/fields/CodeSourceField'),
  'CodeSourceField'
);
const DataModelField = lazyField(
  () => import('../components/detail/fields/DataModelField'),
  'DataModelField'
);
const DataSourceField = lazyField(
  () => import('../components/detail/fields/sql/DataSourceField'),
  'DataSourceField'
);
const LlmModelField = lazyField(
  () => import('../components/detail/fields/LlmModelField'),
  'LlmModelField'
);
const LlmMcpInstancesField = lazyField(
  () => import('../components/detail/fields/LlmMcpInstancesField'),
  'LlmMcpInstancesField'
);
const LlmToolRegistrationsField = lazyField(
  () => import('../components/detail/fields/LlmToolRegistrationsField'),
  'LlmToolRegistrationsField'
);
const LlmPromptMessagesField = lazyField(
  () => import('../components/detail/fields/LlmPromptMessagesField'),
  'LlmPromptMessagesField'
);
const LlmResponseFormatField = lazyField(
  () => import('../components/detail/fields/LlmResponseFormatField'),
  'LlmResponseFormatField'
);
const StartInputFieldsField = lazyField(
  () => import('../components/detail/fields/StartInputFieldsField'),
  'StartInputFieldsField'
);
const StartModelListField = lazyField(
  () => import('../components/detail/fields/StartModelListField'),
  'StartModelListField'
);
const HttpRequestBodyField = lazyField(
  () => import('../components/detail/fields/http-request/HttpRequestBodyField'),
  'HttpRequestBodyField'
);
const HttpRequestCurlImportField = lazyField(
  () =>
    import('../components/detail/fields/http-request/HttpRequestCurlImportField'),
  'HttpRequestCurlImportField'
);
const HttpRequestKeyValuesField = lazyField(
  () =>
    import('../components/detail/fields/http-request/HttpRequestKeyValuesField'),
  'HttpRequestKeyValuesField'
);
const HttpRequestTemplateInput = lazyField(
  () =>
    import('../components/detail/fields/http-request/HttpRequestTemplateInput'),
  'HttpRequestTemplateInput'
);

const ContainerVariablesField = lazyField(
  () => import('../components/detail/fields/containers/ContainerFields'),
  'ContainerVariablesField'
);
const ContainerSelectorField = lazyField(
  () => import('../components/detail/fields/containers/ContainerFields'),
  'ContainerSelectorField'
);
const ContainerBreakConditionField = lazyField(
  () => import('../components/detail/fields/containers/ContainerFields'),
  'ContainerBreakConditionField'
);
const ContainerPositiveIntegerField = lazyField(
  () => import('../components/detail/fields/containers/ContainerFields'),
  'ContainerPositiveIntegerField'
);
const ContainerParallelismField = lazyField(
  () => import('../components/detail/fields/containers/ContainerFields'),
  'ContainerParallelismField'
);

const BYTES_PER_MIB = 1024 * 1024;
const DEFAULT_ENABLED_SWITCH_PATHS = new Set(['config.verify_ssl']);

function getSelectorOptions(
  adapter: SchemaFieldRendererProps['adapter'],
  fieldKey = ''
) {
  return (
    (adapter.getDerived(
      fieldKey ? `selectorOptions:${fieldKey}` : 'selectorOptions'
    ) as FlowSelectorOption[] | null | undefined) ?? []
  );
}

function formatUnavailableSelectorLabel(selector: string[]) {
  return selector.at(-1) ?? '';
}

function hasBindingKind(
  value: unknown,
  kind: string
): value is { kind: string; value: unknown } {
  return (
    typeof value === 'object' &&
    value !== null &&
    'kind' in value &&
    'value' in value &&
    (value as { kind?: unknown }).kind === kind
  );
}

function getBindingValue<T>(value: unknown, kind: string, fallback: T): T {
  return hasBindingKind(value, kind) ? (value.value as T) : fallback;
}

function renderTextField({ adapter, block }: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);

  return (
    <Input
      aria-label={block.label}
      value={typeof value === 'string' ? value : ''}
      onChange={(event) => adapter.setValue(block.path, event.target.value)}
    />
  );
}

function renderNumberField({ adapter, block }: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const usesMibDisplay = block.numberFormat === 'bytes_as_mib';
  const numberValue =
    typeof value === 'number' && Number.isFinite(value) ? value : null;
  const displayValue =
    usesMibDisplay && numberValue !== null
      ? numberValue / BYTES_PER_MIB
      : numberValue;
  const displayMin =
    usesMibDisplay && typeof block.min === 'number'
      ? block.min / BYTES_PER_MIB
      : block.min;
  const displayMax =
    usesMibDisplay && typeof block.max === 'number'
      ? block.max / BYTES_PER_MIB
      : block.max;
  const displayStep =
    usesMibDisplay && typeof block.step === 'number'
      ? block.step / BYTES_PER_MIB
      : block.step;
  const isCompactNumberField =
    block.path === 'config.timeout_ms' ||
    block.path === 'config.max_response_bytes';

  return (
    <InputNumber
      aria-label={block.label}
      className={[
        'agent-flow-editor__number-field',
        isCompactNumberField ? 'agent-flow-editor__number-field--compact' : null
      ]
        .filter(Boolean)
        .join(' ')}
      min={displayMin}
      max={displayMax}
      step={displayStep}
      value={displayValue}
      onChange={(nextValue) => {
        const normalizedValue =
          typeof nextValue === 'number' && Number.isFinite(nextValue)
            ? nextValue
            : null;
        adapter.setValue(
          block.path,
          usesMibDisplay && normalizedValue !== null
            ? Math.round(normalizedValue * BYTES_PER_MIB)
            : normalizedValue
        );
      }}
    />
  );
}

function renderStaticSelectField({ adapter, block }: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);

  return (
    <Select
      aria-label={block.label}
      options={block.options ?? []}
      value={typeof value === 'string' ? value : undefined}
      onChange={(nextValue) => adapter.setValue(block.path, nextValue)}
    />
  );
}

function renderSwitchField({ adapter, block }: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const checked =
    typeof value === 'boolean'
      ? value
      : DEFAULT_ENABLED_SWITCH_PATHS.has(block.path);

  return (
    <Switch
      aria-label={block.label}
      checked={checked}
      onChange={(checked) => adapter.setValue(block.path, checked)}
    />
  );
}

function renderLlmProtocolContextField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const reference = getLlmProtocolContextReference({
    protocol_context: adapter.getValue(block.path)
  });
  const options = getSelectorOptions(adapter, block.path).filter(
    (option) => option.valueType === 'protocol_context'
  );

  return (
    <div
      className="agent-flow-node-detail__context-policy"
      data-testid="agent-flow-llm-protocol-context"
    >
      <Cascader
        changeOnSelect
        allowClear={false}
        aria-label={i18nText('agentFlow', 'auto.protocol_context_variable')}
        className="agent-flow-node-detail__context-select"
        disabled={reference === null}
        options={toCascaderSelectorOptions(options)}
        value={reference?.value ?? []}
        onChange={(nextValue) => {
          const selector = Array.isArray(nextValue)
            ? nextValue.map(String)
            : [];

          if (
            options.some(
              (option) =>
                option.value.length === selector.length &&
                option.value.every(
                  (segment, index) => segment === selector[index]
                )
            )
          ) {
            adapter.setValue(block.path, {
              kind: 'selector',
              value: selector
            });
          }
        }}
      />
      <Switch
        aria-label={block.label}
        checked={reference !== null}
        onChange={(checked) =>
          adapter.setValue(
            block.path,
            checked
              ? {
                  kind: DEFAULT_LLM_PROTOCOL_CONTEXT_REFERENCE.kind,
                  value: [...DEFAULT_LLM_PROTOCOL_CONTEXT_REFERENCE.value]
                }
              : null
          )
        }
      />
    </div>
  );
}

function renderSelectorField(props: SchemaFieldRendererProps) {
  if (props.block.path === 'config.protocol_context') {
    return renderLlmProtocolContextField(props);
  }

  const { adapter, block } = props;

  const value = adapter.getValue(block.path);
  const binding = getBindingValue<string[]>(value, 'selector', []);

  return (
    <SelectorField
      ariaLabel={block.label}
      options={getSelectorOptions(adapter, block.path)}
      value={binding}
      onChange={(nextValue) =>
        adapter.setValue(block.path, {
          kind: 'selector',
          value: nextValue as string[]
        })
      }
    />
  );
}

function renderSelectorListField({ adapter, block }: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const binding = getBindingValue<string[][]>(value, 'selector_list', []);

  return (
    <SelectorField
      ariaLabel={block.label}
      multiple
      options={getSelectorOptions(adapter, block.path)}
      value={binding}
      onChange={(nextValue) =>
        adapter.setValue(block.path, {
          kind: 'selector_list',
          value: nextValue as string[][]
        })
      }
    />
  );
}

function renderVariableGroupsField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const binding = getBindingValue<FlowVariableGroupDocument[]>(
    value,
    'variable_groups',
    []
  );

  return (
    <VariableGroupsField
      ariaLabel={block.label}
      options={getSelectorOptions(adapter, block.path)}
      value={binding}
      onChange={(groups) =>
        adapter.setValue(block.path, {
          kind: 'variable_groups',
          value: groups
        })
      }
    />
  );
}

function renderTemplatedTextField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const selectorOptions = getSelectorOptions(adapter, block.path);
  const isBindingPath = block.path.startsWith('bindings.');
  if (isBindingPath && hasBindingKind(value, 'i18n_text')) {
    const reference = value.value as { key?: unknown };
    const key = typeof reference.key === 'string' ? reference.key : '';
    const messages =
      (adapter.getDerived('messages') as
        | ConsoleReferencedI18nMessage[]
        | null
        | undefined) ?? [];
    const text = messages.find((message) => message.key === key)?.text ?? key;

    return (
      <div data-testid="i18n-text-binding" data-ready="true">
        <Typography.Text>{text}</Typography.Text>
        <br />
        <Typography.Text type="secondary">{key}</Typography.Text>
      </div>
    );
  }
  const stringValue = isBindingPath
    ? hasBindingKind(value, 'templated_text')
      ? getBindingValue<string>(value, 'templated_text', '')
      : hasBindingKind(value, 'selector')
        ? createTemplateSelectorToken(
            getBindingValue<string[]>(value, 'selector', [])
          )
        : ''
    : typeof value === 'string'
      ? value
      : '';

  return (
    <TemplatedTextField
      label={block.label}
      ariaLabel={block.label}
      placeholder={i18nText(
        'agentFlow',
        'auto.support_text_variable_block_enter_left_curly_bracket_quick_reference'
      )}
      options={selectorOptions}
      value={stringValue}
      onChange={(nextValue) =>
        adapter.setValue(
          block.path,
          isBindingPath
            ? { kind: 'templated_text', value: nextValue }
            : nextValue
        )
      }
    />
  );
}

function renderLlmPromptMessagesField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const messages = normalizePromptMessagesBinding(adapter.getValue(block.path));

  return (
    <LlmPromptMessagesField
      options={getSelectorOptions(adapter, block.path)}
      value={messages}
      onChange={(nextValue) =>
        adapter.setValue(block.path, toPromptMessagesBinding(nextValue))
      }
    />
  );
}

function renderLlmContextPolicyField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const contextPolicy = getLlmContextPolicy({
    context_policy: adapter.getValue(block.path)
  });
  const contextOptions = getSelectorOptions(adapter, block.path).filter(
    (option) => outputHasLlmContextSchema(option)
  );
  const selectedSelector =
    contextPolicy.context_selector ?? contextOptions[0]?.value ?? [];
  const selectedValue =
    selectedSelector.length > 0
      ? encodeSelectorValue(selectedSelector)
      : undefined;
  const hasSelectedOption = contextOptions.some(
    (option) => encodeSelectorValue(option.value) === selectedValue
  );
  const selectOptions: Array<{
    label: ReactNode;
    value: string;
    disabled?: boolean;
  }> = contextOptions.map((option) => ({
    label: option.displayLabel,
    value: encodeSelectorValue(option.value)
  }));

  if (selectedValue && !hasSelectedOption) {
    selectOptions.push({
      label: (
        <span className="agent-flow-node-detail__context-select-missing-value">
          {formatUnavailableSelectorLabel(selectedSelector)}
        </span>
      ),
      value: selectedValue,
      disabled: true
    });
  }

  return (
    <div className="agent-flow-node-detail__context-policy">
      <Select
        aria-label={i18nText('agentFlow', 'auto.context_variable')}
        className="agent-flow-node-detail__context-select"
        disabled={contextPolicy.integration_context === 'disabled'}
        options={selectOptions}
        placeholder={i18nText('agentFlow', 'auto.select_context_variable')}
        value={selectedValue}
        onChange={(nextValue) =>
          adapter.setValue(block.path, {
            ...contextPolicy,
            context_selector: decodeSelectorValue(nextValue)
          })
        }
      />
      <Switch
        aria-label={block.label}
        checked={contextPolicy.integration_context === 'enabled'}
        onChange={(checked) =>
          adapter.setValue(block.path, {
            ...contextPolicy,
            integration_context: checked ? 'enabled' : 'disabled',
            context_selector: selectedSelector
          })
        }
      />
    </div>
  );
}

function renderLlmExternalReasoningPolicyField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const externalReasoningPolicy = getLlmExternalReasoningPolicy({
    external_reasoning_policy: adapter.getValue(block.path)
  });

  return (
    <Switch
      aria-label={block.label}
      checked={externalReasoningPolicy.follow_external_reasoning}
      onChange={(checked) =>
        adapter.setValue(block.path, {
          follow_external_reasoning: checked
        })
      }
    />
  );
}

function renderNamedBindingsField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const binding = getBindingValue<Array<{ name: string; selector: string[] }>>(
    value,
    'named_bindings',
    []
  );
  const fields =
    (adapter.getValue('config.data_model_fields') as
      | AgentFlowDataModelFieldOption[]
      | null
      | undefined) ?? [];
  const isDataModelPayload = block.path === 'bindings.payload';
  const nameOptions = isDataModelPayload
    ? fields.reduce<Array<{ value: string; label: string }>>(
        (options, field) => {
          if (field.writable === false) {
            return options;
          }

          options.push({
            value: field.code,
            label: field.title || field.code
          });
          return options;
        },
        []
      )
    : undefined;

  return (
    <NamedBindingsField
      ariaLabel={block.label}
      options={getSelectorOptions(adapter, block.path)}
      value={binding}
      nameOptions={nameOptions}
      namePlaceholder={
        isDataModelPayload ? i18nText('agentFlow', 'auto.field') : undefined
      }
      selectorLabel={isDataModelPayload ? 'variable' : undefined}
      addButtonLabel={
        isDataModelPayload
          ? i18nText('agentFlow', 'auto.add_new_field_assignment')
          : undefined
      }
      onChange={(nextValue) =>
        adapter.setValue(block.path, {
          kind: 'named_bindings',
          value: nextValue
        })
      }
    />
  );
}

function findSelectorOption(options: FlowSelectorOption[], selector: string[]) {
  return options.find(
    (option) =>
      option.value.length === selector.length &&
      option.value.every((segment, index) => selector[index] === segment)
  );
}

function normalizeBindingValueType(valueType: string | undefined) {
  return valueType?.startsWith('array') ? 'array' : valueType;
}

function normalizeCodeInputExpression(
  expression: NonNullable<ReturnType<typeof getNamedBindingExpression>>,
  valueType: string | undefined
) {
  const normalizedValueType = normalizeBindingValueType(valueType);

  if (
    expression.kind === 'selector' &&
    (normalizedValueType === 'string' || normalizedValueType === 'number')
  ) {
    return {
      kind: 'templated_text' as const,
      value: createTemplateSelectorToken(expression.selector)
    };
  }

  return expression;
}

function normalizeTemplatedNamedBindingEntries(
  value: unknown,
  options: FlowSelectorOption[]
) {
  return getBindingValue<TemplatedNamedBindingValue[]>(
    value,
    'named_bindings',
    []
  ).map((entry) => {
    const expression = getNamedBindingExpression(entry) ?? {
      kind: 'constant' as const,
      value: ''
    };
    const valueType =
      entry.valueType ??
      (expression.kind === 'selector'
        ? findSelectorOption(options, expression.selector)?.valueType
        : undefined);

    return {
      name: entry.name,
      valueType,
      value: normalizeCodeInputExpression(expression, valueType)
    };
  });
}

function renderTemplatedNamedBindingsField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const options = getSelectorOptions(adapter, block.path);
  const binding = normalizeTemplatedNamedBindingEntries(value, options);

  return (
    <TemplatedNamedBindingsField
      ariaLabel={block.label}
      options={options}
      value={binding}
      onChange={(nextValue: TemplatedNamedBindingValue[]) =>
        adapter.setValue(block.path, {
          kind: 'named_bindings',
          value: nextValue
        })
      }
    />
  );
}

function renderConditionGroupField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const binding = getBindingValue<FlowConditionGroupDocument>(
    value,
    'condition_group',
    { operator: 'and', conditions: [] }
  );

  return (
    <ConditionGroupField
      ariaLabel={block.label}
      options={getSelectorOptions(adapter, block.path)}
      value={binding}
      onChange={(nextValue) =>
        adapter.setValue(block.path, {
          kind: 'condition_group',
          value: nextValue
        })
      }
    />
  );
}

function renderIfElseBranchesField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const binding = getBindingValue<{ branches: IfElseBranchDocument[] }>(
    value,
    'if_else_branches',
    { branches: [] }
  );

  return (
    <IfElseBranchesField
      ariaLabel={block.label}
      options={getSelectorOptions(adapter, block.path)}
      value={normalizeIfElseBranches(binding.branches)}
      onChange={(branches) =>
        adapter.setValue(block.path, {
          kind: 'if_else_branches',
          value: { branches }
        })
      }
    />
  );
}

function renderStateWriteField({ adapter, block }: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const binding = getBindingValue<
    Array<{ path: string[]; operator: string; source: string[] | null }>
  >(value, 'state_write', []);

  return (
    <StateWriteField
      ariaLabel={block.label}
      options={getSelectorOptions(adapter, block.path)}
      value={binding as never}
      onChange={(nextValue) =>
        adapter.setValue(block.path, {
          kind: 'state_write',
          value: nextValue
        })
      }
    />
  );
}

function renderVariableAssignmentField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const binding = getBindingValue<VariableAssignmentValue[]>(
    value,
    'state_write',
    []
  );
  const conversationVariables =
    (adapter.getDerived('conversationVariables') as
      | AgentFlowConversationVariable[]
      | null
      | undefined) ?? [];

  return (
    <VariableAssignmentField
      ariaLabel={block.label}
      conversationVariables={conversationVariables}
      selectorOptions={getSelectorOptions(adapter, block.path)}
      value={binding}
      onChange={(nextValue) =>
        adapter.setValue(block.path, {
          kind: 'state_write',
          value: nextValue
        })
      }
    />
  );
}

function renderOutputContractDefinitionField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const outputs = Array.isArray(value)
    ? (value as FlowNodeDocument['outputs'])
    : [];
  const node = adapter.getDerived('node') as FlowNodeDocument | undefined;

  return (
    <OutputContractDefinitionField
      title={block.label}
      selectorForKey={node?.type === 'code' ? codeOutputSelector : undefined}
      syncTitleWithKey={node?.type === 'code'}
      value={outputs}
      onChange={(nextValue) => adapter.setValue(block.path, nextValue)}
    />
  );
}

function renderCodeSourceField({ adapter, block }: SchemaFieldRendererProps) {
  return (
    <CodeSourceField
      label={block.label}
      value={adapter.getValue(block.path)}
      onChange={(nextValue) => adapter.setValue(block.path, nextValue)}
    />
  );
}

function renderSqlSourceField({ adapter, block }: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const sql = getBindingValue<string>(value, 'templated_text', '');

  return (
    <CodeSourceField
      label={block.label}
      language="sql"
      value={sql}
      variableOptions={getSelectorOptions(adapter, block.path)}
      onChange={(nextValue) =>
        adapter.setValue(block.path, {
          kind: 'templated_text',
          value: nextValue
        })
      }
    />
  );
}

function renderStartInputFieldsField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const node = adapter.getDerived('node') as FlowNodeDocument | undefined;
  const workflowTriggerContext = adapter.getDerived('workflowTriggerContext');
  const triggerType =
    typeof workflowTriggerContext === 'object' &&
    workflowTriggerContext !== null &&
    'triggerType' in workflowTriggerContext &&
    typeof workflowTriggerContext.triggerType === 'string'
      ? workflowTriggerContext.triggerType
      : null;
  const workflowStartFieldContract =
    typeof workflowTriggerContext === 'object' &&
    workflowTriggerContext !== null &&
    'workflowStartFieldContract' in workflowTriggerContext
      ? workflowTriggerContext.workflowStartFieldContract
      : null;
  const configFields =
    typeof workflowStartFieldContract === 'object' &&
    workflowStartFieldContract !== null &&
    'config_fields' in workflowStartFieldContract &&
    Array.isArray(workflowStartFieldContract.config_fields)
      ? (workflowStartFieldContract.config_fields as ConsoleApplicationNodeContractField[])
      : [];
  const inputTypeContract = configFields.find(
    (field) => field.key === 'config.input_fields[].inputType'
  );
  const sourceContract = configFields.find(
    (field) => field.key === 'config.input_fields[].source'
  );
  const contractKind: StartInputContractKind =
    node?.type === 'workflow_start'
      ? triggerType === 'event'
        ? 'workflow_event'
        : triggerType === 'schedule'
          ? 'workflow_schedule'
          : 'workflow_http'
      : 'agent';
  const sourceOptions =
    contractKind === 'workflow_http'
      ? (sourceContract?.allowed_values ?? [])
          .filter(
            (value): value is StartInputSourceOption['value'] =>
              value === 'path' ||
              value === 'query' ||
              value === 'body' ||
              value === 'form'
          )
          .map((value) => ({ value, label: value }))
      : [];

  return (
    <StartInputFieldsField
      contractKind={contractKind}
      inputTypeContract={inputTypeContract}
      sourceContract={sourceContract}
      title={block.label}
      value={adapter.getValue(block.path)}
      sourceOptions={sourceOptions}
      onChange={(nextValue) => adapter.setValue(block.path, nextValue)}
    />
  );
}

function renderStartModelListField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  return (
    <StartModelListField
      title={block.label}
      value={adapter.getValue(block.path)}
      onChange={(nextValue) => adapter.setValue(block.path, nextValue)}
    />
  );
}

function renderDataModelQueryField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const value = adapter.getValue(block.path);
  const binding = normalizeDataModelQueryBindingValue(
    getBindingValue(value, 'data_model_query', DATA_MODEL_QUERY_DEFAULT_VALUE)
  );
  const fields =
    (adapter.getValue('config.data_model_fields') as
      | AgentFlowDataModelFieldOption[]
      | null
      | undefined) ?? [];
  const dataModelCode = adapter.getValue('config.data_model_code');

  return (
    <DataModelQueryField
      ariaLabel={block.label}
      hasDataModelSelected={
        typeof dataModelCode === 'string' && dataModelCode.trim().length > 0
      }
      fields={fields}
      selectorOptions={getSelectorOptions(adapter, block.path)}
      value={binding}
      includePagination={
        (adapter.getDerived('node') as FlowNodeDocument | null | undefined)
          ?.type === 'data_model_list'
      }
      onChange={(nextValue) =>
        adapter.setValue(block.path, {
          kind: 'data_model_query',
          value: normalizeDataModelQueryBindingValue(nextValue)
        })
      }
    />
  );
}

function renderHttpRequestKeyValuesField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  return (
    <HttpRequestKeyValuesField
      ariaLabel={block.label}
      options={getSelectorOptions(adapter, block.path)}
      value={adapter.getValue(block.path)}
      onChange={(nextValue) => adapter.setValue(block.path, nextValue)}
    />
  );
}

function renderHttpRequestEndpointField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  const methodValue = adapter.getValue('config.method');
  const urlValue = adapter.getValue(block.path);

  return (
    <div className="agent-flow-http-request-endpoint">
      <Select
        aria-label={i18nText('agentFlow', 'auto.request_method')}
        className="agent-flow-http-request-endpoint__method"
        options={HTTP_REQUEST_METHOD_OPTIONS}
        value={typeof methodValue === 'string' ? methodValue : 'GET'}
        onChange={(nextValue) => adapter.setValue('config.method', nextValue)}
      />
      <HttpRequestTemplateInput
        ariaLabel={block.label}
        label={block.label}
        options={getSelectorOptions(adapter, block.path)}
        value={typeof urlValue === 'string' ? urlValue : ''}
        onChange={(nextValue) => adapter.setValue(block.path, nextValue)}
      />
    </div>
  );
}

function renderHttpRequestBodyField({
  adapter,
  block
}: SchemaFieldRendererProps) {
  return (
    <HttpRequestBodyField
      binaryValue={adapter.getValue('bindings.binary')}
      bodyType={adapter.getValue(block.path)}
      bodyValue={adapter.getValue('bindings.body')}
      formDataValue={adapter.getValue('bindings.form_data')}
      options={getSelectorOptions(adapter, block.path)}
      urlencodedValue={adapter.getValue('bindings.urlencoded')}
      onBinaryChange={(nextValue) =>
        adapter.setValue('bindings.binary', nextValue)
      }
      onBodyChange={(nextValue) => adapter.setValue('bindings.body', nextValue)}
      onBodyTypeChange={(nextValue) => adapter.setValue(block.path, nextValue)}
      onFormDataChange={(nextValue) =>
        adapter.setValue('bindings.form_data', nextValue)
      }
      onUrlencodedChange={(nextValue) =>
        adapter.setValue('bindings.urlencoded', nextValue)
      }
    />
  );
}

function renderHttpRequestCurlImportField({
  adapter
}: SchemaFieldRendererProps) {
  return (
    <HttpRequestCurlImportField
      onBodyChange={(nextValue) => adapter.setValue('bindings.body', nextValue)}
      onBodyTypeChange={(nextValue) =>
        adapter.setValue('config.body_type', nextValue)
      }
      onHeadersChange={(nextValue) =>
        adapter.setValue('bindings.headers', nextValue)
      }
      onMethodChange={(nextValue) =>
        adapter.setValue('config.method', nextValue)
      }
      onParamsChange={(nextValue) =>
        adapter.setValue('bindings.params', nextValue)
      }
      onUrlChange={(nextValue) => adapter.setValue('config.url', nextValue)}
    />
  );
}

export const agentFlowFieldRenderers = {
  container_variables: ContainerVariablesField,
  container_selector: ContainerSelectorField,
  container_break_condition: ContainerBreakConditionField,
  container_positive_integer: ContainerPositiveIntegerField,
  container_parallelism: ContainerParallelismField,
  text: renderTextField,
  static_select: renderStaticSelectField,
  switch: renderSwitchField,
  data_model: DataModelField,
  data_model_query: renderDataModelQueryField,
  data_source: DataSourceField,
  code_source: renderCodeSourceField,
  sql_source: renderSqlSourceField,
  llm_model: LlmModelField,
  llm_mcp_instances: LlmMcpInstancesField,
  llm_context_policy: renderLlmContextPolicyField,
  llm_external_reasoning_policy: renderLlmExternalReasoningPolicyField,
  llm_tool_registrations: LlmToolRegistrationsField,
  llm_prompt_messages: renderLlmPromptMessagesField,
  llm_response_format: LlmResponseFormatField,
  number: renderNumberField,
  selector: renderSelectorField,
  selector_list: renderSelectorListField,
  variable_groups: renderVariableGroupsField,
  templated_text: renderTemplatedTextField,
  named_bindings: renderNamedBindingsField,
  templated_named_bindings: renderTemplatedNamedBindingsField,
  condition_group: renderConditionGroupField,
  if_else_branches: renderIfElseBranchesField,
  state_write: renderStateWriteField,
  variable_assignment: renderVariableAssignmentField,
  output_contract_definition: renderOutputContractDefinitionField,
  start_input_fields: renderStartInputFieldsField,
  start_model_list: renderStartModelListField,
  notification: NotificationField,
  http_request_network_egress: HttpRequestNetworkEgressField,
  http_request_endpoint: renderHttpRequestEndpointField,
  http_request_key_values: renderHttpRequestKeyValuesField,
  http_request_body: renderHttpRequestBodyField,
  http_request_curl_import: renderHttpRequestCurlImportField,
  header_alias: ({ adapter, block }) => {
    const value = adapter.getValue(block.path);

    return (
      <Input
        aria-label={block.label}
        className="agent-flow-editor__inspector-title-input"
        value={typeof value === 'string' ? value : ''}
        onChange={(event) => adapter.setValue(block.path, event.target.value)}
      />
    );
  },
  header_description: ({ adapter, block }) => {
    const value = adapter.getValue(block.path);

    return (
      <Input.TextArea
        aria-label={block.label}
        autoSize={{ minRows: 1, maxRows: 3 }}
        className="agent-flow-editor__inspector-description-input"
        placeholder={i18nText('agentFlow', 'auto.add_description')}
        value={typeof value === 'string' ? value : ''}
        onChange={(event) => adapter.setValue(block.path, event.target.value)}
      />
    );
  }
} satisfies Record<string, SchemaFieldRenderer>;
