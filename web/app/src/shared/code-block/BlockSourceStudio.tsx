import type { OnMount } from '@monaco-editor/react';
import { Alert, Button } from 'antd';
import type { ReactNode } from 'react';
import { useLayoutEffect, useState } from 'react';

import { i18nText } from '../i18n/text';
import { StudioWindow } from './window/StudioWindow';
import { useStudioFrame } from './window/studio-frame';
import {
  BlockSourceEditor,
  type BlockSourceEditorDiagnostic
} from './BlockSourceEditor';
import type {
  BlockSourceDeclarationLoader,
  BlockSourceExtraLib
} from './extra-lib';
import {
  BlockStudioWorkspace,
  type BlockStudioSection
} from './BlockStudioWorkspace';
import './block-source-studio.css';

export interface BlockSourceStudioProps<
  Section extends BlockStudioSection = BlockStudioSection
> {
  contextComment: string;
  dirty: boolean;
  editorDiagnostics?: readonly BlockSourceEditorDiagnostic[];
  editorHeader?: ReactNode;
  editorNotice?: ReactNode;
  errorMessage?: string | null;
  extraLibs?: readonly BlockSourceExtraLib[];
  declarationLoader?: BlockSourceDeclarationLoader;
  initialSection: Section;
  loading: boolean;
  sourceFailed?: boolean;
  open: boolean;
  owner: string;
  path: string;
  readOnly: boolean;
  canRun?: boolean;
  saving: boolean;
  sections: readonly Section[];
  source: string;
  testId: string;
  windowId: string;
  onChange: (source: string, modelPath?: string) => void;
  onClose: () => void;
  onEditorMount?: OnMount;
  onInjectContext: (source: string, contextComment: string) => string;
  onReset: () => void;
  onRun: (source: string) => void;
  onSave: () => void;
  renderResource: (section: Exclude<Section, 'code'>) => ReactNode;
}

const EMPTY_EDITOR_DIAGNOSTICS: readonly BlockSourceEditorDiagnostic[] = [];
const EMPTY_EXTRA_LIBS: readonly BlockSourceExtraLib[] = [];

export function BlockSourceStudio<Section extends BlockStudioSection>(
  props: BlockSourceStudioProps<Section>
) {
  const frame = useStudioFrame();
  if (frame) return <BlockSourceStudioWindow {...props} />;
  return (
    <StudioWindow {...props} standalone>
      <BlockSourceStudioWindow {...props} />
    </StudioWindow>
  );
}

function BlockSourceStudioWindow<Section extends BlockStudioSection>(
  props: BlockSourceStudioProps<Section>
) {
  const frame = useStudioFrame()!;
  if (!frame.visible) return null;
  return <StudioContent {...props} />;
}

function StudioContent<Section extends BlockStudioSection>({
  contextComment,
  dirty,
  editorDiagnostics = EMPTY_EDITOR_DIAGNOSTICS,
  editorHeader,
  editorNotice,
  errorMessage,
  extraLibs = EMPTY_EXTRA_LIBS,
  declarationLoader,
  initialSection,
  loading,
  sourceFailed,
  onChange,
  onEditorMount,
  onInjectContext,
  onReset,
  onRun,
  onSave,
  path,
  readOnly,
  canRun = true,
  renderResource,
  saving,
  sections,
  source,
  windowId
}: BlockSourceStudioProps<Section>) {
  const frame = useStudioFrame()!;
  const { setDirty } = frame;
  // A new section request must not remount Monaco or discard its undo stack.
  const [selection, setSelection] = useState<{
    initial: BlockStudioSection;
    active: BlockStudioSection;
  }>({ initial: initialSection, active: initialSection });
  const setActiveSection = (active: BlockStudioSection) =>
    setSelection({ initial: initialSection, active });
  if (selection.initial !== initialSection) setActiveSection(initialSection);

  useLayoutEffect(() => {
    setDirty(windowId, dirty);
  }, [dirty, setDirty, windowId]);

  const status = loading
    ? i18nText('frontstage', 'auto.code_loading')
    : dirty
      ? i18nText('frontstage', 'auto.not_saved')
      : i18nText('frontstage', 'auto.synced');

  return (
    <>
      {frame.header(
        status,
        <>
          <Button
            disabled={loading || readOnly || saving}
            onClick={() => {
              if (!loading && !readOnly && !saving)
                onChange(onInjectContext(source, contextComment));
            }}
          >
            {i18nText('frontstage', 'auto.inject_context')}
          </Button>
          <Button
            disabled={!dirty || loading || readOnly || saving}
            onClick={() => {
              if (!readOnly) onReset();
            }}
          >
            {i18nText('frontstage', 'auto.reset')}
          </Button>
          <Button
            disabled={!dirty || loading || readOnly || saving}
            loading={saving}
            onClick={() => {
              if (!readOnly) onSave();
            }}
          >
            {i18nText('frontstage', 'auto.save')}
          </Button>
          <Button
            disabled={!canRun || loading || saving}
            type="primary"
            onClick={() => {
              if (!canRun || loading || saving) return;
              onRun(source);
              setActiveSection('run');
            }}
          >
            {i18nText('frontstage', 'auto.run')}
          </Button>
        </>
      )}
      <BlockStudioWorkspace
        activeSection={selection.active}
        onSectionChange={setActiveSection}
        renderResource={(section) =>
          renderResource(section as Exclude<Section, 'code'>)
        }
        sections={sections}
        windowWidth={frame.width}
        editor={
          <main className="frontstage-jsx-studio__editor-panel">
            <div className="frontstage-jsx-studio__editor-header">
              {editorHeader}
            </div>
            <div className="frontstage-jsx-studio__editor-notice">
              {editorNotice}
              {errorMessage ? (
                <Alert title={errorMessage} showIcon type="error" />
              ) : null}
            </div>
            <div className="frontstage-jsx-studio__monaco">
              <BlockSourceEditor
                ariaLabel={i18nText('frontstage', 'auto.code')}
                diagnostics={editorDiagnostics}
                extraLibs={extraLibs}
                declarationLoader={declarationLoader}
                height="100%"
                path={path}
                readOnly={loading || readOnly || saving}
                value={source}
                onChange={(nextSource, modelPath) => {
                  if (!readOnly) onChange(nextSource, modelPath);
                }}
                onMount={onEditorMount}
                onOpeningChange={frame.setOpening}
                sourceLoading={loading}
                sourceFailed={sourceFailed}
              />
            </div>
          </main>
        }
      />
    </>
  );
}
