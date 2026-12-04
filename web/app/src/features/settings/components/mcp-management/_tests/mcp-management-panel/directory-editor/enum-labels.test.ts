import { expect, test } from 'vitest';
import { appI18n } from '../../../../../../../shared/i18n/app-i18n';
import {
  mcpRiskLabel,
  mcpRiskOptions,
  mcpStatusLabel,
  mcpStatusOptions
} from '../../../i18n/enum-labels';

test('MCP labels follow locale; known values round-trip and unknown server values remain inspectable', () => {
  const en = appI18n.getFixedT('en_US', 'settingsMcpManagement');
  const zh = appI18n.getFixedT('zh_Hans', 'settingsMcpManagement');
  for (const options of [mcpStatusOptions, mcpRiskOptions]) {
    expect(options(en).map((o) => o.value)).toEqual(
      options(zh).map((o) => o.value)
    );
    for (const { label, value } of options(en)) {
      expect(label).toBe(value[0].toUpperCase() + value.slice(1));
      expect(options(zh).find((o) => o.value === value)?.label).toMatch(
        /\p{Script=Han}/u
      );
    }
  }
  expect(mcpRiskLabel('future-risk', zh)).toBe('future-risk');
  expect(mcpStatusLabel('future-state', en)).toBe('future-state');
});
