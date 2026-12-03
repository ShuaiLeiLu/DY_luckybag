window.__zhisuanAutoPauseLive = true;
(() => {
    if (window.__zhisuanEarlyLiveOptInstalled) return;
    window.__zhisuanEarlyLiveOptInstalled = true;
    const proto = window.HTMLMediaElement && window.HTMLMediaElement.prototype;
    if (proto && !proto.__zhisuanOrigPlay) {
        proto.__zhisuanOrigPlay = proto.play;
        proto.play = function () {
            if (window.__zhisuanAutoPauseLive) {
                try { this.muted = true; if (!this.paused) this.pause(); } catch {}
                return Promise.resolve();
            }
            return proto.__zhisuanOrigPlay.apply(this, arguments);
        };
    }
    const applyStyle = () => {
        if (!window.__zhisuanAutoPauseLive || document.getElementById('__zhisuan-live-opt-style')) return;
        const style = document.createElement('style');
        style.id = '__zhisuan-live-opt-style';
        style.textContent = 'div[data-e2e="hour-rank-entrance"],.Le05kxO_.WDEuOF0B,#GiftTrayLayout,#BottomLayout,#TipsLayout,.danmaku-container,xg-danmu,[data-e2e="danmaku"]{display:none!important;visibility:hidden!important;}';
        (document.head || document.documentElement)?.appendChild(style);
    };
    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', applyStyle, { once: true });
    } else {
        applyStyle();
    }
})();
