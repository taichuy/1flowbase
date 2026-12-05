import { AuthBootstrap } from '../features/auth/components/AuthBootstrap';
import { useAuthStore } from '../state/auth-store';
import { ApplicationBootBoundary } from './ApplicationBootBoundary';
import { ApplicationRuntimeBootstrap } from './ApplicationRuntimeBootstrap';

export function App() {
  const isAuth = useAuthStore((s) => s.sessionStatus === 'authenticated');
  return (
    <AuthBootstrap>
      <ApplicationBootBoundary resetKey={isAuth ? '1' : '0'}>
        <ApplicationRuntimeBootstrap />
      </ApplicationBootBoundary>
    </AuthBootstrap>
  );
}
