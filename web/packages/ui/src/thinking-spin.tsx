import LoadingOutlined from '@ant-design/icons/es/icons/LoadingOutlined';
import Spin from 'antd/es/spin';
import type { PropsWithChildren } from 'react';

const color = 'var(--color-accent, #1677ff)';
export const thinkingLabel = 'thinking';
const arc = <LoadingOutlined spin style={{ color, fontSize: 48 }} />;

// The explicit arc also keeps this Spin independent of the provider's default indicator.
export function ThinkingSpin({ children }: PropsWithChildren) {
  const spin = (
    <Spin
      indicator={arc}
      description={thinkingLabel}
      styles={{
        section: { gap: 12 },
        description: { color, fontSize: 14, lineHeight: 1 }
      }}
    >
      {children}
    </Spin>
  );
  return children == null ? (
    <div role="status" aria-label={thinkingLabel} style={{ display: 'inline-flex' }}>
      {spin}
    </div>
  ) : spin;
}
