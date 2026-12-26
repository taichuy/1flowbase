import fs from 'node:fs';
import path from 'node:path';

import { describe, expect, test } from 'vitest';

const cssSource = ['block-source-studio.css', 'window/studio-window.css']
  .map((file) =>
    fs.readFileSync(
      path.resolve(import.meta.dirname, '../../../../shared/code-block', file),
      'utf8'
    )
  )
  .join('\n');

function cssBlock(selector: string): string {
  return (
    cssSource.match(
      new RegExp(`(?:^|\\n)${selector}\\s*\\{[\\s\\S]*?\\n\\}`)
    )?.[0] ?? ''
  );
}

describe('TSX Studio layout', () => {
  test('AC-001 keeps the editor header and notice above a Monaco row that fills the remaining height', () => {
    const workspace = cssBlock('\\.frontstage-jsx-studio__workspace');
    expect(workspace).toContain('minmax(0, 1fr) 8px');
    expect(workspace).toContain(
      'minmax(260px, var(--resource-panel-width, 320px))'
    );
    expect(workspace).toContain('44px;');
    expect(cssBlock('\\.frontstage-jsx-studio__editor-panel')).toContain(
      'grid-column: 1;'
    );
    expect(cssBlock('\\.frontstage-jsx-studio__editor-panel')).toContain(
      'grid-row: 1;'
    );
    expect(cssBlock('\\.frontstage-jsx-studio__editor-panel')).toContain(
      'grid-template-rows: auto auto minmax(0, 1fr);'
    );
    expect(cssBlock('\\.frontstage-jsx-studio__resource-panel')).toContain(
      'grid-column: 3;'
    );
    expect(cssBlock('\\.frontstage-jsx-studio__resource-panel')).toContain(
      'grid-row: 1;'
    );
    expect(cssBlock('\\.frontstage-jsx-studio__rail')).toContain(
      'grid-column: 4;'
    );
    expect(cssBlock('\\.frontstage-jsx-studio__rail')).toContain(
      'grid-row: 1;'
    );
  });

  test('keeps the right rail while the code-only editor consumes the remaining width', () => {
    expect(
      cssBlock('\\.frontstage-jsx-studio__workspace--code-only')
    ).toContain('grid-template-columns: minmax(0, 1fr) 44px;');
    expect(cssSource).toContain(
      '.frontstage-jsx-studio__workspace--code-only\n  .frontstage-jsx-studio__resource-panel {\n  display: none;'
    );
  });

  test('allows window header actions to shrink within a mobile viewport', () => {
    expect(cssBlock('\\.frontstage-jsx-studio__window-actions')).toContain(
      'min-width: 0;'
    );
  });
});
