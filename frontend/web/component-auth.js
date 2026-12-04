'use strict';

const rememberedUserKey = 'rememberedUser';

function setAuthMode(registering) {
  registerMode = registering;
  get('auth-submit').textContent = registering ? '完成注册' : '立即登录';
  const loginTab = get('auth-tab-login');
  const registerTab = get('auth-tab-register');
  if (loginTab && registerTab) {
    loginTab.classList.toggle('is-active', !registering);
    loginTab.setAttribute('aria-selected', String(!registering));
    registerTab.classList.toggle('is-active', registering);
    registerTab.setAttribute('aria-selected', String(registering));
  }
  const password = get('password');
  password.value = '';
  password.type = 'password';
  const inviteField = get('invite-code-field');
  if (inviteField) inviteField.hidden = !registering;
  if (get('invite-code')) get('invite-code').value = '';
  if (get('auth-options')) get('auth-options').hidden = registering;
  if (registering) get('remember-password').checked = false;
  password.autocomplete = registering ? 'new-password' : 'current-password';
  message('auth-message', '');
}

function readRememberedLogin() {
  try {
    const saved = JSON.parse(localStorage.getItem(rememberedUserKey) || 'null');
    if (saved && typeof saved.userName === 'string') {
      const rememberPassword = saved.rememberPassword !== false;
      return {
        userName: saved.userName,
        password: rememberPassword && typeof saved.password === 'string' ? saved.password : '',
        rememberPassword,
      };
    }
  } catch { /* ignore */ }
  return { userName: '', password: '', rememberPassword: false };
}

function writeRememberedLogin(value) {
  try {
    localStorage.setItem(rememberedUserKey, JSON.stringify({
      userName: value?.userName || '',
      password: (value?.rememberPassword && value?.password) || '',
      rememberPassword: value?.rememberPassword === true,
    }));
    return true;
  } catch {
    return false;
  }
}

function clearRememberedPasswordOnly(userName) {
  const saved = readRememberedLogin();
  writeRememberedLogin({
    userName: userName ?? saved.userName,
    password: '',
    rememberPassword: saved.rememberPassword,
  });
}

function restoreRememberedLogin() {
  const saved = readRememberedLogin();
  get('remember-password').checked = saved.rememberPassword === true;
  if (saved.userName) get('username').value = saved.userName;
  get('password').value = saved.rememberPassword ? saved.password : '';
}

function validateAuthCredentials() {
  const userName = get('username').value.trim();
  const password = get('password').value;
  if (!userName) { message('auth-message', '请输入用户名', true); return null; }
  if (userName.length < 6 || userName.length > 20) { message('auth-message', '用户名长度在 6 到 20 个字符', true); return null; }
  if (!/^[a-zA-Z0-9]+$/.test(userName)) { message('auth-message', '用户名只能包含英文字母和数字', true); return null; }
  if (!password) { message('auth-message', '请输入密码', true); return null; }
  if (password.length < 6 || password.length > 20) { message('auth-message', '密码长度在 6 到 20 个字符', true); return null; }
  return { userName, password };
}

function showAuth(text = '', failed = false) {
  authenticated = false;
  currentUserInfo = null;
  templateCacheKey = undefined;
  get('workspace').hidden = true;
  get('auth').hidden = false;
  ZApp.runResets();
  setAuthMode(false);
  message('auth-message', text, failed);
  get('username').focus();
  void restoreRememberedLogin();
}

(function mountAuthComponent() {
  const { el, icon, SegmentedControl, Checkbox, Button, IconButton } = ZUI;
  const host = get('auth');
  if (!host) return;

  const tabs = SegmentedControl({
    ariaLabel: '账号操作',
    pill: false,
    fill: true,
    role: 'tablist',
    itemRole: 'tab',
    value: 'login',
    items: [
      { id: 'auth-tab-login', value: 'login', label: '登录' },
      { id: 'auth-tab-register', value: 'register', label: '注册' },
    ],
    onChange: mode => {
      if (busy) return;
      if (mode === 'login' && registerMode) {
        setAuthMode(false);
        void restoreRememberedLogin();
      } else if (mode === 'register' && !registerMode) {
        setAuthMode(true);
      }
    },
  });

  function createLoginWealthScene() {
    const ns = 'http://www.w3.org/2000/svg';
    const svgEl = (tag, attrs = {}, ...children) => {
      const node = document.createElementNS(ns, tag);
      for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
      for (const c of children) if (c) node.append(c);
      return node;
    };
    const svg = svgEl('svg', {
      class: 'brand-scene',
      viewBox: '0 0 400 400',
      preserveAspectRatio: 'xMidYMid slice',
      'aria-hidden': 'true',
      focusable: 'false',
    },
      svgEl('g', { class: 'brand-scene__frame', fill: 'none', stroke: '#0878b9' },
        svgEl('path', { d: 'M-24 96h92v92M424 304h-92v-92M76-24v68M324 424v-68' }),
        svgEl('path', { d: 'M30 300c48-52 82-52 130 0s82 52 130 0 82-52 134 0' }),
        svgEl('path', { d: 'M-8 328c45-48 78-48 123 0s78 48 123 0 78-48 123 0 78 48 123 0' })
      ),
      svgEl('g', { transform: 'translate(245 138)' },
        svgEl('g', { class: 'brand-scene__mark' },
          svgEl('path', { class: 'brand-scene__diamond', d: 'm78 0 78 78-78 78L0 78Z' }),
          svgEl('path', { class: 'brand-scene__s', d: 'M108 42H67a24 24 0 0 0 0 48h22a24 24 0 0 1 0 48H47' }),
          svgEl('path', { class: 'brand-scene__s-accent', d: 'm51 117-4 21 21 4' })
        )
      ),
      svgEl('g', { class: 'brand-scene__nodes' },
        svgEl('circle', { cx: 72, cy: 112, r: 5 }),
        svgEl('circle', { cx: 333, cy: 84, r: 4 }),
        svgEl('circle', { cx: 112, cy: 315, r: 3 }),
        svgEl('circle', { cx: 357, cy: 274, r: 5 })
      ),
      svgEl('path', { class: 'brand-scene__orbit', d: 'M356 274c-20-35-44-60-72-75' })
    );
    return el('div', { className: 'auth-background', attrs: { 'aria-hidden': 'true' } }, svg);
  }

  const stage = el('div', { className: 'auth-stage' },
    el('div', { className: 'auth-panel' },
      el('div', { className: 'auth-tabs-wrap' }, tabs),
      el('form', { id: 'auth-form', className: 'auth-form stack', attrs: { novalidate: '' } },
        el('div', { className: 'auth-field' },
          el('label', { attrs: { for: 'username' }, text: '用户名' }),
          el('div', { className: 'input-affix' },
            el('input', {
              id: 'username',
              name: 'username',
              placeholder: '请输入 6–20 位字母或数字',
              attrs: { autocomplete: 'username', maxlength: '20' },
            })
          )
        ),
        el('div', { className: 'auth-field' },
          el('label', { attrs: { for: 'password' }, text: '密码' }),
          el('div', { className: 'input-affix input-affix--password' },
            el('input', {
              id: 'password',
              name: 'password',
              type: 'password',
              placeholder: '请输入密码',
              attrs: { autocomplete: 'current-password', maxlength: '20' },
            }),
            IconButton({
              id: 'toggle-password-visibility',
              label: '切换密码可见性',
              iconName: 'eye',
              className: 'password-eye-btn',
              onClick: () => {
                const input = get('password');
                input.type = input.type === 'password' ? 'text' : 'password';
              },
            })
          )
        ),
        el('div', { id: 'invite-code-field', className: 'auth-field', hidden: true },
          el('label', { attrs: { for: 'invite-code' }, text: '邀请码' }),
          el('div', { className: 'input-affix' },
            el('input', {
              id: 'invite-code',
              name: 'inviteCode',
              placeholder: '请输入邀请码',
              attrs: { autocomplete: 'off', maxlength: '64', spellcheck: 'false' },
            })
          )
        ),
        el('div', { id: 'auth-options', className: 'auth-options' },
          el('label', { id: 'remember-login', className: 'checkbox-row' },
            el('input', {
              id: 'remember-password',
              type: 'checkbox',
              on: {
                change: event => {
                  if (!event.currentTarget.checked) {
                    writeRememberedLogin({ userName: get('username').value.trim(), password: '', rememberPassword: false });
                  }
                },
              },
            }),
            el('span', { text: '记住密码' })
          ),
          Button({
            id: 'auth-reset-account',
            label: '重置',
            className: 'device-unbind-link',
            onClick: async () => {
              const creds = validateAuthCredentials();
              if (!creds) return;
              const { userName, password } = creds;
              const confirmed = await ZUI.confirm({
                title: '确认重置',
                content: ZUI.el('p', { className: 'zui-confirm__content' }, '确定重置账号 ', ZUI.el('strong', { text: userName }), ' 吗？'),
                okText: '确认重置',
                cancelText: '取消',
              });
              if (!confirmed) return;
              void run(get('auth-reset-account'), 'auth-message', async () => {
                await invoke('unbindByCredentials', { userName, password });
                message('auth-message', '');
                showToast('账号重置成功，请重新登录');
              });
            },
          })
        ),
        Button({
          id: 'auth-submit',
          type: 'submit',
          label: '立即登录',
          variant: 'primary',
          className: 'submit-button',
        }),
        el('p', { id: 'auth-message', className: 'message', attrs: { role: 'status' } })
      )
    )
  );

  host.replaceChildren(createLoginWealthScene(), stage);

  get('auth-form').addEventListener('submit', event => {
    event.preventDefault();
    const creds = validateAuthCredentials();
    if (!creds) return;
    const { userName, password } = creds;
    const inviteCode = (get('invite-code')?.value ?? '').trim();
    if (registerMode && !inviteCode) {
      message('auth-message', '请输入邀请码', true);
      return;
    }
    if (registerMode && inviteCode.length > 64) {
      message('auth-message', '邀请码格式不正确', true);
      return;
    }
    void run(get('auth-submit'), 'auth-message', async () => {
      if (registerMode) {
        await invoke('register', { userName, password, inviteCode });
        setAuthMode(false);
        get('username').value = userName;
        get('password').value = password;
        get('auth-submit').focus();
        message('auth-message', '');
        showToast('注册成功，请登录');
        return;
      }
      const rememberPassword = get('remember-password').checked;
      const account = await invoke('login', { userName, password });
      unwrap(await window.mygo.call('Workspace.SetScheduledCollectionCookies', availableCollectionCookies()));
      writeRememberedLogin({ userName: account.userName || userName, password, rememberPassword });
      get('password').value = '';
      authenticated = true;
      templateCacheKey = `zhisuan-task-templates:${account.userName}`;
      updateCurrentUserMeta(account);
      get('auth').hidden = true;
      get('workspace').hidden = false;
      void checkBrowserRuntime();
      if (typeof window.refreshStatusbarAd === 'function') void window.refreshStatusbarAd();
      if (typeof window.checkBeijingTimeDeviation === 'function') void window.checkBeijingTimeDeviation();
      if (typeof window.refreshNotificationSoundPrefs === 'function') void window.refreshNotificationSoundPrefs();
      if (typeof window.syncWindowAutoArrangeConfig === 'function') void window.syncWindowAutoArrangeConfig();
      openView('task-board');
      if (typeof readLiveTaskConcurrency === 'function') void readLiveTaskConcurrency();
      if (typeof readTemplateCache === 'function' && typeof refreshTemplatesWithCache === 'function') {
        const cachedTemplates = readTemplateCache();
        if (cachedTemplates.length) renderTemplates(normalizeLoadedTemplates(cachedTemplates));
        try {
          const refreshed = await refreshTemplatesWithCache();
          if (!refreshed) showToast('任务模板同步失败，当前使用本地缓存', true);
        } catch (error) {
          if (!authenticated) return;
          showToast(error.message || '任务模板同步失败', true);
        }
      }
    });
  });
})();
