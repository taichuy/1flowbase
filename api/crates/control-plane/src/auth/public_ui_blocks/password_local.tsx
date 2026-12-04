import { ArrowLeftOutlined } from '@ant-design/icons';
import { useState } from 'react';
import { Alert, Button, Input, Space } from 'antd';

type AuthInputs = {
  login_entry_id?: string;
  authenticator_selection_available?: boolean;
  public_variables?: {
    self_registration_enabled?: boolean;
  };
};

type AuthContext = {
  inputs: AuthInputs;
  ui?: { locale?: string };
  api: {
    post<TResponse = unknown>(
      path: string,
      request?: { body?: unknown }
    ): Promise<TResponse>;
  };
  events: {
    emit(event: string): void;
  };
};

export default function PasswordLocalAuth({ ctx }: { ctx: AuthContext }) {
  const [mode, setMode] = useState<'sign_in' | 'sign_up'>('sign_in');
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<Error | 'sign_in' | 'sign_up' | null>(
    null
  );
  const [identifier, setIdentifier] = useState('');
  const [password, setPassword] = useState('');
  const [account, setAccount] = useState('');
  const [email, setEmail] = useState('');
  const zh = ctx.ui?.locale === 'zh_Hans';
  const errorMessage =
    error === 'sign_in'
      ? zh
        ? '登录失败'
        : 'Authentication failed'
      : error === 'sign_up'
        ? zh
          ? '注册失败'
          : 'Registration failed'
        : error?.message;
  const signIn = zh ? '登录' : 'Sign in';
  const createAccount = zh ? '创建账号' : 'Create an account';
  const passwordLabel = zh ? '密码' : 'Password';
  const registrationEnabled =
    ctx.inputs.public_variables?.self_registration_enabled === true;
  const authenticatorSelectionAvailable =
    ctx.inputs.authenticator_selection_available === true;

  const submitSignIn = async (event) => {
    event.preventDefault();
    setPending(true);
    setError(null);
    try {
      await ctx.api.post('/api/public/auth/sign-in', {
        body: {
          login_entry_id: ctx.inputs.login_entry_id,
          identifier,
          password
        }
      });
    } catch (cause) {
      setError(cause instanceof Error ? cause : 'sign_in');
    } finally {
      setPending(false);
    }
  };

  const submitSignUp = async (event) => {
    event.preventDefault();
    setPending(true);
    setError(null);
    try {
      await ctx.api.post('/api/public/auth/sign-up', {
        body: {
          login_entry_id: ctx.inputs.login_entry_id,
          account,
          email,
          password
        }
      });
    } catch (cause) {
      setError(cause instanceof Error ? cause : 'sign_up');
    } finally {
      setPending(false);
    }
  };

  return (
    <Space direction="vertical" size="middle" style={{ width: '100%' }}>
      {authenticatorSelectionAvailable ? (
        <Button
          aria-label={zh ? '返回其他登录方式' : 'Back to other sign-in options'}
          disabled={pending}
          icon={<ArrowLeftOutlined aria-hidden="true" />}
          onClick={() => ctx.events.emit('authenticator_selector_requested')}
          style={{ alignSelf: 'flex-start' }}
          type="text"
        />
      ) : null}
      <h2>{mode === 'sign_in' ? signIn : createAccount}</h2>
      {errorMessage ? (
        <Alert type="error" showIcon message={errorMessage} />
      ) : null}
      {mode === 'sign_in' ? (
        <form onSubmit={submitSignIn} style={{ display: 'grid', gap: 12 }}>
          <label style={{ display: 'grid', gap: 6 }}>
            {zh ? '账号或邮箱' : 'Account or email'}
            <Input
              required
              autoComplete="username"
              value={identifier}
              onChange={(event) => setIdentifier(event.target.value)}
            />
          </label>
          <label style={{ display: 'grid', gap: 6 }}>
            {passwordLabel}
            <Input
              required
              type="password"
              autoComplete="current-password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
          </label>
          <Button htmlType="submit" type="primary" block loading={pending}>
            {signIn}
          </Button>
        </form>
      ) : (
        <form onSubmit={submitSignUp} style={{ display: 'grid', gap: 12 }}>
          <label style={{ display: 'grid', gap: 6 }}>
            {zh ? '账号' : 'Account'}
            <Input
              required
              autoComplete="username"
              value={account}
              onChange={(event) => setAccount(event.target.value)}
            />
          </label>
          <label style={{ display: 'grid', gap: 6 }}>
            {zh ? '邮箱' : 'Email'}
            <Input
              type="email"
              autoComplete="email"
              value={email}
              onChange={(event) => setEmail(event.target.value)}
            />
          </label>
          <label style={{ display: 'grid', gap: 6 }}>
            {passwordLabel}
            <Input
              required
              type="password"
              autoComplete="new-password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
          </label>
          <Button htmlType="submit" type="primary" block loading={pending}>
            {zh ? '注册' : 'Register'}
          </Button>
        </form>
      )}
      {registrationEnabled ? (
        <Button
          type="link"
          disabled={pending}
          onClick={() =>
            setMode((current) =>
              current === 'sign_in' ? 'sign_up' : 'sign_in'
            )
          }
        >
          {mode === 'sign_in'
            ? createAccount
            : zh
              ? '返回登录'
              : 'Back to sign in'}
        </Button>
      ) : null}
    </Space>
  );
}
