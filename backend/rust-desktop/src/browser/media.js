pause => {
    const timerKey = '__zhisuanLocalPauseVideoTimer';
    const playbackKey = '__zhisuanLocalPausedPlayback';
    const canvasKey = '__zhisuanLocalPausedCanvases';
    const playback = window[playbackKey] ?? new Map();
    const canvases = window[canvasKey] ?? new Map();
    window.__zhisuanAutoPauseLive = pause === true;
    const restoreVideo = (video, original) => {
        try {
            video.play = original.play;
            video.muted = original.muted;
        } catch {}
        playback.delete(video);
    };
    const restoreCanvas = (canvas, original) => {
        try {
            canvas.width = original.width;
            canvas.height = original.height;
        } catch {}
        try {
            canvas.style.display = original.display;
        } catch {}
        canvases.delete(canvas);
    };
    const tuneCanvases = compress => {
        for (const [canvas, original] of canvases) {
            if (!document.contains(canvas)) restoreCanvas(canvas, original);
        }
        for (const canvas of document.querySelectorAll('canvas')) {
            if (compress) {
                if (!canvases.has(canvas)) {
                    canvases.set(canvas, { width: canvas.width, height: canvas.height, display: canvas.style.display });
                    try {
                        canvas.width = 1;
                        canvas.height = 1;
                    } catch {}
                }
                try {
                    canvas.style.display = 'none';
                } catch {}
            } else if (canvases.has(canvas)) {
                restoreCanvas(canvas, canvases.get(canvas));
            }
        }
    };
    if (!pause) {
        if (window[timerKey] !== undefined) clearInterval(window[timerKey]);
        delete window[timerKey];
        for (const [video, original] of playback) {
            restoreVideo(video, original);
        }
        delete window[playbackKey];
        for (const [canvas, original] of canvases) {
            restoreCanvas(canvas, original);
        }
        delete window[canvasKey];
        document.getElementById('__zhisuan-live-opt-style')?.remove();
        return;
    }
    window[playbackKey] = playback;
    window[canvasKey] = canvases;
    const simplifyRoom = () => {
        try {
            const qualitySelectorDom = document.querySelector('div[data-e2e="quality-selector"]');
            if (qualitySelectorDom && qualitySelectorDom.lastChild && qualitySelectorDom.lastChild.firstChild) {
                if (!qualitySelectorDom.lastChild.firstChild.style.background) {
                    qualitySelectorDom.lastChild.click();
                }
            }
            for (const element of document.querySelectorAll('div[data-e2e="hour-rank-entrance"], .Le05kxO_.WDEuOF0B, #GiftTrayLayout, #BottomLayout, #TipsLayout')) {
                element.remove();
            }
            for (const closeComments of document.querySelectorAll('.KH9DQgyz, .chatroom_close')) {
                closeComments.click();
            }
        } catch {}
        for (const [video, original] of playback) {
            if (!document.contains(video)) restoreVideo(video, original);
        }
        for (const video of document.querySelectorAll('video')) {
            try {
                if (!playback.has(video)) {
                    playback.set(video, { play: video.play, muted: video.muted });
                    video.play = () => Promise.resolve();
                }
                video.muted = true;
                if (!video.paused) video.pause();
            } catch {}
        }
        tuneCanvases(true);
    };
    simplifyRoom();
    if (window[timerKey] === undefined) window[timerKey] = setInterval(simplifyRoom, 1000);
}
