import {
  act,
  fireEvent,
  render,
  screen,
  waitFor
} from '@testing-library/react';
import { beforeEach, expect, test, vi } from 'vitest';

import { BlockSourceEditor } from '../BlockSourceEditor';
import * as typeSupport from '../monaco-type-support';

interface EditorHarnessProps {
  onChange?: (value?: string) => void;
  onMount?: (editor: unknown, monaco: unknown) => void;
}

const editorHarness = vi.hoisted(() => ({
  props: null as EditorHarnessProps | null
}));

vi.mock('@monaco-editor/react', () => ({
  default: (props: EditorHarnessProps) => {
    editorHarness.props = props;
    return <div />;
  }
}));

vi.mock('../monaco-runtime', () => ({
  loadMonacoEditorModule: vi.fn(() => import('@monaco-editor/react'))
}));

beforeEach(() => {
  editorHarness.props = null;
});

test('retries a rejected editor import without leaving a rejected lazy boundary', async () => {
  const { loadMonacoEditorModule } = await import('../monaco-runtime');
  vi.mocked(loadMonacoEditorModule).mockRejectedValueOnce(new Error('offline'));
  render(
    <BlockSourceEditor
      ariaLabel="TSX"
      path="file:///retry.tsx"
      value=""
      onChange={vi.fn()}
    />
  );
  fireEvent.click(await screen.findByRole('button'));
  await waitFor(() => expect(editorHarness.props).not.toBeNull());
  expect(screen.queryByRole('button')).not.toBeInTheDocument();
});

test('AC-001 accepts React default imports supported by the Native React runtime', async () => {
  const setCompilerOptions = vi.fn();
  const monaco = {
    languages: {
      typescript: {
        JsxEmit: { Preserve: 'preserve' },
        ModuleResolutionKind: { NodeJs: 'node-js' },
        ScriptTarget: { ES2022: 'es2022' },
        typescriptDefaults: { setCompilerOptions }
      }
    }
  };

  render(
    <BlockSourceEditor
      ariaLabel="TSX source"
      path="file:///block.tsx"
      value="import React from 'react';"
      onChange={vi.fn()}
    />
  );
  await waitFor(() => expect(editorHarness.props).not.toBeNull());
  act(() => editorHarness.props?.onMount?.({ getModel: () => null }, monaco));

  await waitFor(() => expect(setCompilerOptions).toHaveBeenCalledWith(
    expect.objectContaining({
      allowSyntheticDefaultImports: true,
      esModuleInterop: true
    })
  ));
});

test('registers Monaco declarations that arrive after the editor mounts', async () => {
  const dispose = vi.fn();
  const addExtraLib = vi.fn(() => ({ dispose }));
  const monaco = {
    MarkerSeverity: { Error: 8 },
    editor: { setModelMarkers: vi.fn() },
    languages: {
      typescript: {
        JsxEmit: { Preserve: 'preserve' },
        ModuleResolutionKind: { NodeJs: 'node-js' },
        ScriptTarget: { ES2022: 'es2022' },
        typescriptDefaults: {
          addExtraLib,
          setCompilerOptions: vi.fn()
        }
      }
    }
  };
  const props = {
    ariaLabel: 'TSX source',
    path: 'file:///block.tsx',
    readOnly: false,
    value: 'export default {};',
    onChange: vi.fn()
  };
  const view = render(<BlockSourceEditor {...props} extraLibs={[]} />);

  await waitFor(() => expect(editorHarness.props).not.toBeNull());
  act(() => {
    editorHarness.props?.onMount?.({ getModel: () => null }, monaco);
  });
  expect(addExtraLib).not.toHaveBeenCalled();

  view.rerender(
    <BlockSourceEditor
      {...props}
      extraLibs={[
        {
          source: '@1flowbase/block-sdk',
          filePath: 'file:///node_modules/@1flowbase/block-sdk/index.d.ts',
          content: "declare module '@1flowbase/block-sdk' {}"
        }
      ]}
    />
  );

  await waitFor(() =>
    expect(addExtraLib).toHaveBeenCalledWith(
      "declare module '@1flowbase/block-sdk' {}",
      'file:///node_modules/@1flowbase/block-sdk/index.d.ts'
    )
  );
});

test('AC-001 attributes source changes to the current Monaco document path', async () => {
  const onChange = vi.fn();
  const model = {
    uri: {
      toString: () => 'file:///frontstage/page-1/blocks/child.tsx'
    }
  };
  const editor = { getModel: () => model };
  const monaco = {
    MarkerSeverity: { Error: 8 },
    editor: { setModelMarkers: vi.fn() },
    languages: {
      typescript: {
        JsxEmit: { Preserve: 'preserve' },
        ModuleResolutionKind: { NodeJs: 'node-js' },
        ScriptTarget: { ES2022: 'es2022' },
        typescriptDefaults: {
          addExtraLib: vi.fn(() => ({ dispose: vi.fn() })),
          setCompilerOptions: vi.fn()
        }
      }
    }
  };

  render(
    <BlockSourceEditor
      ariaLabel="TSX source"
      path="file:///frontstage/page-1/blocks/root.tsx"
      value="root source"
      onChange={onChange}
    />
  );
  await waitFor(() => expect(editorHarness.props).not.toBeNull());
  await act(async () => {
    editorHarness.props?.onMount?.(editor, monaco);
    editorHarness.props?.onChange?.('');
  });

  expect(onChange).toHaveBeenCalledWith(
    '',
    'file:///frontstage/page-1/blocks/child.tsx'
  );
});

test('projects source diagnostics into Monaco markers and clears them', async () => {
  const setModelMarkers = vi.fn();
  const model = {};
  const editor = { getModel: () => model };
  const monaco = {
    MarkerSeverity: { Error: 8 },
    editor: { setModelMarkers },
    languages: {
      typescript: {
        JsxEmit: { Preserve: 'preserve' },
        ModuleResolutionKind: { NodeJs: 'node-js' },
        ScriptTarget: { ES2022: 'es2022' },
        typescriptDefaults: {
          addExtraLib: vi.fn(() => ({ dispose: vi.fn() })),
          setCompilerOptions: vi.fn()
        }
      }
    }
  };
  const props = {
    ariaLabel: 'TSX source',
    path: 'file:///block.tsx',
    readOnly: false,
    value: "import value from 'dayjs';",
    onChange: vi.fn()
  };
  const view = render(
    <BlockSourceEditor
      {...props}
      diagnostics={[
        {
          code: 'import_denied',
          message: "Import source 'dayjs' is not allowed.",
          sourceLocation: { line: 1, column: 1 }
        }
      ]}
    />
  );

  await waitFor(() => expect(editorHarness.props).not.toBeNull());
  act(() => {
    editorHarness.props?.onMount?.(editor, monaco);
  });
  expect(setModelMarkers).toHaveBeenLastCalledWith(
    model,
    '1flowbase:block-source:file:///block.tsx',
    [
      expect.objectContaining({
        code: 'import_denied',
        message: "Import source 'dayjs' is not allowed.",
        severity: 8,
        startLineNumber: 1,
        startColumn: 1
      })
    ]
  );

  view.rerender(<BlockSourceEditor {...props} diagnostics={[]} />);
  await waitFor(() =>
    expect(setModelMarkers).toHaveBeenLastCalledWith(
      model,
      '1flowbase:block-source:file:///block.tsx',
      []
    )
  );
});

test('accepts input before TypeScript support, then hydrates new-import completion', async () => {
  const current = { source: 'current', filePath: 'file:///current.d.ts', content: 'export const current: string;' };
  const next = { source: 'new-import', filePath: 'file:///next.d.ts', content: 'export const next: string;' };
  const loader = { loadForSource: vi.fn(async () => [current]), loadAll: vi.fn(async () => [current, next]) };
  const dispose = vi.fn();
  const addExtraLib = vi.fn(() => ({ dispose }));
  const registerCompletionItemProvider = vi.fn((_language: string, _provider: unknown) => ({ dispose: vi.fn() }));
  const model = { uri: { toString: () => 'file:///source.tsx' } };
  const editor = { getModel: () => model, hasTextFocus: () => true, trigger: vi.fn() };
  const monaco = {
    MarkerSeverity: { Error: 8 }, editor: { setModelMarkers: vi.fn() },
    languages: { registerCompletionItemProvider, typescript: {
      JsxEmit: { Preserve: 'preserve' },
      ModuleResolutionKind: { NodeJs: 'node-js' },
      ScriptTarget: { ES2022: 'es2022' },
      typescriptDefaults: { addExtraLib, setCompilerOptions: vi.fn() }
    } }
  };
  let finishSupport!: () => void;
  const support = vi.spyOn(typeSupport, 'loadMonacoTypeScript').mockImplementationOnce(
    () => new Promise((resolve) => {
      finishSupport = () => resolve(monaco.languages.typescript as unknown as Awaited<ReturnType<typeof typeSupport.loadMonacoTypeScript>>);
    })
  );
  const onChange = vi.fn();
  const view = render(<BlockSourceEditor ariaLabel="source" path="file:///source.tsx" value="import 'current'" onChange={onChange} declarationLoader={loader} />);
  await waitFor(() => expect(editorHarness.props).not.toBeNull());
  act(() => {
    editorHarness.props?.onMount?.(editor, monaco);
    editorHarness.props?.onChange?.('changed');
  });
  expect(onChange).toHaveBeenCalledWith('changed', 'file:///source.tsx');
  expect(screen.getByRole('group', { name: 'source' })).toHaveAttribute('aria-busy', 'false');
  expect(addExtraLib).not.toHaveBeenCalled();
  await waitFor(() => expect(support).toHaveBeenCalled());
  await act(async () => finishSupport());
  await waitFor(() => expect(addExtraLib).toHaveBeenCalledWith(current.content, current.filePath));
  expect(loader.loadAll).not.toHaveBeenCalled();
  const provider = registerCompletionItemProvider.mock.calls[0]?.[1] as unknown as {
    provideCompletionItems(model: unknown, position: unknown, context: unknown, token: unknown): Promise<unknown>;
  };
  await act(async () => { await provider.provideCompletionItems(model, {}, {}, { isCancellationRequested: false }); });
  expect(addExtraLib).toHaveBeenCalledWith(next.content, next.filePath);
  await waitFor(() => expect(editor.trigger).toHaveBeenCalledWith('native-declarations', 'editor.action.triggerSuggest', {}));
  view.unmount();
  expect(dispose).toHaveBeenCalledTimes(2);
  support.mockRestore();
});

test('keeps one window loader through drawer, runtime, editor mount and source readiness', async () => {
  const { StudioPending, StudioWindow } = await import('../window/StudioWindow');
  const { BlockSourceStudio } = await import('../BlockSourceStudio');
  const props = { open: true, owner: 'test', testId: 'studio', windowId: 'studio', onClose: vi.fn() };
  const studio = (loading: boolean) => (
    <StudioWindow {...props}>
      <BlockSourceStudio {...props} loading={loading} contextComment="" dirty={false}
        initialSection="code" path="file:///test.tsx" readOnly={false} saving={false}
        sections={['code']} source={loading ? '' : 'ready'} onChange={vi.fn()}
        onInjectContext={vi.fn()} onReset={vi.fn()} onRun={vi.fn()} onSave={vi.fn()}
        renderResource={() => null} />
    </StudioWindow>
  );
  const view = render(<StudioWindow {...props}><StudioPending /></StudioWindow>);
  const loader = screen.getByRole('status', { name: 'thinking' });
  view.rerender(studio(true));
  await waitFor(() => expect(editorHarness.props).not.toBeNull());
  expect(screen.getByRole('status', { name: 'thinking' })).toBe(loader);
  await act(async () => editorHarness.props?.onMount?.({ getModel: () => null }, {
    languages: { typescript: { JsxEmit: {}, ModuleResolutionKind: {}, ScriptTarget: {}, typescriptDefaults: { setCompilerOptions: vi.fn() } } }
  }));
  expect(screen.getByRole('status', { name: 'thinking' })).toBe(loader);
  view.rerender(studio(false));
  expect(loader).not.toBeInTheDocument();
  view.rerender(studio(true));
  expect(screen.queryByRole('status', { name: 'thinking' })).not.toBeInTheDocument();
});

test('closing a narrow window never writes its fallback size to the workspace', async () => {
  const { StudioPending, StudioWindow } = await import('../window/StudioWindow');
  vi.stubGlobal('innerWidth', 768);
  try {
    const window = (open: boolean) => (
      <StudioWindow open={open} owner="test" testId="narrow" windowId="narrow" onClose={vi.fn()}>
        <StudioPending />
      </StudioWindow>
    );
    const view = render(window(true));
    expect(screen.getByRole('dialog')).toBeVisible();
    view.rerender(window(false));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    view.rerender(window(true));
    expect(screen.getByRole('dialog')).toBeVisible();
  } finally {
    vi.unstubAllGlobals();
  }
});
