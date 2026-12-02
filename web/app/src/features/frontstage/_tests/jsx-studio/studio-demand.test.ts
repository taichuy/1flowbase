import { beforeEach, expect, test, vi } from 'vitest';

const demand = vi.hoisted(() => ({
  studio: vi.fn(),
  monaco: vi.fn(async () => ({ default: () => null })),
  declarations: vi.fn(async () => [])
}));
vi.mock('../../components/jsx-studio/FrontstageJsxStudioDrawer', () => {
  demand.studio();
  return { FrontstageJsxStudioDrawer: () => null };
});
vi.mock('../../../../shared/code-block/monaco-runtime', () => ({
  loadMonacoEditorModule: demand.monaco
}));
vi.mock('../../lib/native-modules/editor-declarations', () => ({
  frontstageNativeDeclarationLoader: { loadForSource: demand.declarations }
}));

beforeEach(() => {
  vi.resetModules();
  vi.clearAllMocks();
});

test('edit intent prewarms only the shared editor core', async () => {
  const module = await import('../../lib/jsx-studio/studio-demand');
  module.prewarmFrontstageStudioEditor();
  await vi.waitFor(() => expect(demand.monaco).toHaveBeenCalledWith());
  expect(demand.studio).not.toHaveBeenCalled();
  expect(demand.declarations).not.toHaveBeenCalled();
});

test('loading the boundary itself does not fetch Studio and the first action shares the preparation flight', async () => {
  const module = await import('../../lib/jsx-studio/studio-demand');
  expect(demand.studio).not.toHaveBeenCalled();
  const preparation = module.prepareFrontstageStudio();
  const firstClick = module.loadFrontstageStudio();
  expect(module.loadFrontstageStudio()).toBe(firstClick);
  expect(await firstClick).toHaveProperty('FrontstageJsxStudioDrawer');
  await preparation;
  expect(demand.studio).toHaveBeenCalledOnce();
});

test('opening Studio is not gated on unrelated declaration preparation finishing', async () => {
  let finish!: (value: never[]) => void;
  const declarations = new Promise<never[]>((resolve) => {
    finish = resolve;
  });
  demand.declarations.mockReturnValueOnce(declarations);
  const module = await import('../../lib/jsx-studio/studio-demand');
  const prepared = vi.fn();
  const preparation = module.prepareFrontstageStudio().then(prepared);
  const opened = vi.fn();
  const opening = module.loadFrontstageStudio().then(opened);
  try {
    await vi.waitFor(() => {
      expect(demand.declarations).toHaveBeenCalledExactlyOnceWith('');
      expect(opened).toHaveBeenCalledExactlyOnceWith({
        FrontstageJsxStudioDrawer: expect.any(Function)
      });
    });
    expect(prepared).not.toHaveBeenCalled();
  } finally {
    finish([]);
    await Promise.all([opening, preparation]);
  }
  expect(prepared).toHaveBeenCalledExactlyOnceWith(undefined);
});
