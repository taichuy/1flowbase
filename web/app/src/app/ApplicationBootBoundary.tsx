import { discardDocumentScene } from '../features/auth/components/hero/document-motion';
import {
  Component,
  type ErrorInfo,
  type PropsWithChildren,
  type ReactNode
} from 'react';

import { bootFailureCopy } from './bootstrap/boot-failure-copy';
import {
  matchesDevModuleGraphError,
  recoverDevModuleGraph
} from './bootstrap/dev-module-recovery';

type ApplicationBootBoundaryProps = PropsWithChildren<{
  resetKey?: string;
}>;

type ApplicationBootBoundaryState = {
  error: Error | null;
};

class BootBoundaryInner extends Component<
  PropsWithChildren,
  ApplicationBootBoundaryState
> {
  state: ApplicationBootBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ApplicationBootBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, errorInfo: ErrorInfo) {
    console.error('[1flowbase-runtime] application failed', {
      error,
      componentStack: errorInfo.componentStack
    });
    discardDocumentScene();
    if (import.meta.env.DEV && matchesDevModuleGraphError(error)) {
      recoverDevModuleGraph(error);
    }
  }

  render(): ReactNode {
    const { error } = this.state;
    if (!error) return this.props.children;

    const { language, title, detail, retry } = bootFailureCopy(error);
    return (
      <div className="application-bootstrap-failure" role="alert" lang={language}>
        <strong>{title}</strong>
        <span>{detail}</span>
        <button type="button" onClick={() => window.location.reload()}>
          {retry}
        </button>
      </div>
    );
  }
}

export function ApplicationBootBoundary({
  resetKey,
  children
}: ApplicationBootBoundaryProps): ReactNode {
  return <BootBoundaryInner key={resetKey}>{children}</BootBoundaryInner>;
}
