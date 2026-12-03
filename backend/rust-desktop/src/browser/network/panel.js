() => {
    const panel = document.querySelector('#lottery_close_cotainer');
    const icon = document.querySelector('.dVxrjT_h');
    const verification = !!document.querySelector('iframe[src^="https://rmc.bytedance.com/verifycenter/captcha/v2"]');
    const isVisible = node => !!node && node.getClientRects().length > 0
        && getComputedStyle(node).visibility === 'visible';
    const visible = isVisible(panel);
    const elements = visible ? Array.from(panel.querySelectorAll('*')) : [];
    const shown = text => elements.some(node => node.textContent.trim() === text && isVisible(node));
    const joined = elements.some(node => node.tagName === 'DIV' && Array.from(node.childNodes)
        .some(child => child.nodeType === Node.TEXT_NODE && child.textContent === '已参与') && isVisible(node));
    const recharge = document.querySelector('#recharge-web')?.innerText;
    return JSON.stringify({
        verification,
        icon: isVisible(icon),
        visible,
        joined,
        join: shown('一键发评论参与福袋'),
        insufficientBalance: /钻石余额不足|余额不足\s*[，,]?\s*请(先)?充值/.test(recharge),
        draw: shown('恭喜你！') !== shown('没抽中福袋'),
        text: visible ? panel.innerText : '',
    });
}
