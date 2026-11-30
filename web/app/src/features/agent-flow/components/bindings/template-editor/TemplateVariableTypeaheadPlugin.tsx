import { Empty } from 'antd';
import { createPortal } from 'react-dom';
import { useContext } from 'react';
import type { CSSProperties, KeyboardEvent, RefObject } from 'react';

import { DocumentAnalysisContext } from '../../../api/analysis/context';
import { LoadingState } from '../../../../../shared/ui/loading-state/LoadingState';

import type { FlowSelectorOption } from '../../../lib/selector-options';
import { i18nText } from '../../../../../shared/i18n/text';

interface TemplateVariableTypeaheadPluginProps {
  open: boolean;
  options: FlowSelectorOption[];
  query: string;
  activeIndex: number;
  position?: {
    left: number;
    top: number;
    width: number;
  } | null;
  popupRef?: RefObject<HTMLDivElement | null>;
  onKeyDown: (event: KeyboardEvent<HTMLDivElement | HTMLInputElement>) => void;
  onSelect: (selector: string[]) => void;
}

export function TemplateVariableTypeaheadPlugin({
  open,
  options,
  query,
  activeIndex,
  position,
  popupRef,
  onKeyDown,
  onSelect
}: TemplateVariableTypeaheadPluginProps) {
  const analysisStatus = useContext(DocumentAnalysisContext)?.status;
  const emptyDescription = analysisStatus === 'unconfirmed'
    ? i18nText('agentFlow', 'analysis.candidates_after_save')
    : query.trim().length > 0
      ? i18nText('agentFlow', 'auto.matching_variable_found')
      : i18nText('agentFlow', 'auto.no_variables_available');
  const popupStyle: CSSProperties | undefined = position
    ? {
        left: `${position.left}px`,
        top: `${position.top}px`,
        width: `${position.width}px`
      }
    : undefined;

  if (!open || analysisStatus === 'error') {
    return null;
  }

  const popup = (
    <div
      ref={popupRef}
      className="agent-flow-templated-text-field__typeahead"
      role="listbox"
      aria-label={i18nText("agentFlow", "auto.variable_suggestions")}
      style={popupStyle}
      onKeyDown={onKeyDown}
      onMouseDown={(event) => event.preventDefault()}
    >
      {analysisStatus === 'pending' ? (
        <LoadingState compact />
      ) : options.length === 0 ? (
        <div className="agent-flow-templated-text-field__typeahead-empty">
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description={emptyDescription}
          />
        </div>
      ) : (
        options.map((option, optionIndex) => (
          <button
            key={option.value.join('.')}
            type="button"
            role="option"
            aria-selected={activeIndex === optionIndex}
            className={
              activeIndex === optionIndex
                ? 'agent-flow-templated-text-field__typeahead-option agent-flow-templated-text-field__typeahead-option--active'
                : 'agent-flow-templated-text-field__typeahead-option'
            }
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => onSelect(option.value)}
          >
            {option.displayLabel}
          </button>
        ))
      )}
    </div>
  );

  if (typeof document === 'undefined') {
    return popup;
  }

  return createPortal(popup, document.body);
}
