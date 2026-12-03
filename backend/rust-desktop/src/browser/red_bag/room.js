(node, destination) => {
    const url = new URL(location.href);
    const expected = new URL(destination);
    if (node !== document.documentElement || url.origin !== expected.origin ||
        url.pathname.replace(/\/$/, '') !== expected.pathname.replace(/\/$/, '')) {
        return 'null';
    }
    const visible = element => {
        const bounds = element.getBoundingClientRect();
        return bounds.width > 0 && bounds.height > 0 && getComputedStyle(element).visibility === 'visible';
    };
    const icons = document.querySelectorAll('.redpacket-short-touch');
    const shells = document.querySelectorAll('#short_touch_land_redpacket_land iframe');
    return JSON.stringify({
        icon: icons.length === 1 && visible(icons[0]),
        shellVisible: shells.length === 1 && visible(shells[0]),
        verification: !!document.querySelector('iframe[src^="https://rmc.bytedance.com/verifycenter/captcha/v2"]'),
        insufficientBalance: /钻石余额不足|余额不足\s*[，,]?\s*请(先)?充值/.test(
            document.querySelector('#recharge-web')?.innerText),
        fansClubFrames: [...document.querySelectorAll('#RightPanelLayout iframe')].filter(visible).length,
    });
}
