'use strict';

(function initUptimeClock() {
  const el = get('app-uptime');
  if (!el) return;
  const startedAt = Date.now();
  const pad = n => String(n).padStart(2, '0');
  const tick = () => {
    const secs = Math.floor((Date.now() - startedAt) / 1000);
    const days = Math.floor(secs / 86400);
    const h = Math.floor((secs % 86400) / 3600);
    const m = Math.floor((secs % 3600) / 60);
    const s = secs % 60;
    el.textContent = `${days}天${pad(h)}小时${pad(m)}分钟${pad(s)}秒`;
  };
  tick();
  setInterval(tick, 1000);
})();

resetTemplate();
void restoreRememberedLogin();
void readWindowPin();
dismissLoadingPage();
