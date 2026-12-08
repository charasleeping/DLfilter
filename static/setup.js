/* First-run installation and a small, shared background-collection indicator. */
(() => {
    const english = {
        interface:'Interface',theme:'Light / dark',catalogue:'Catalogue',coverage:'Supported IDs: RJ, BJ and VJ. Available works and translated titles depend on the catalogue you install.',destination:'Save to',source:'Download source',download:'Download catalogue',import:'Import catalogue ZIP',permission:'Downloading contacts the source shown above and uses local disk space. Choose Download to continue, or import a ZIP you already have.',cancel:'Cancel installation',search:'Start searching',titles:'Preferred title languages',collect:'Choose the languages you search in.',consent:'Collection contacts DLsite in the background. It can take hours.',whileCollecting:'Keep DLFilter open and search using available titles meanwhile.',start:'Save and collect in background',pause:'Pause collection',closing:'Keep the launcher window open while using DLFilter. Closing it stops the server; collected titles are saved for next time.',back:'Back to Search',settings:'Catalogue settings',idle:'Choose a download or import a serving catalogue ZIP.',running:'In progress',complete:'Complete',error:'Could not finish. Check the details below and retry.',cancelled:'Cancelled; retry when ready.',paused:'Paused; completed titles are saved.',download_phase:'Downloading catalogue',extract:'Checking and extracting catalogue',prepare:'Preparing search indexes',ready:'Catalogue ready',processed:'Processed',added:'Titles added',remaining:'Remaining',connection:'Cannot connect to DLFilter. Keep the launcher open and retry.',saved:'Preferences saved. Collection begins when the catalogue is ready.',size:'Download size',unknown:'Shown when download starts',retry:'Try again',details:'Details',background:'Collecting titles in background',title_complete:'Selected title languages are up to date for this catalogue.',title_idle:'No title collection is running.',title_problem:'Title collection needs attention',title_paused:'Title collection paused'
    };
    const texts = {
        en_US:english,
        ja_JP:{interface:'表示言語',theme:'ライト / ダーク',catalogue:'カタログ',coverage:'RJ・BJ・VJ に対応。収録作品と翻訳タイトルはカタログによって異なります。',destination:'保存先',source:'ダウンロード元',download:'カタログをダウンロード',import:'カタログ ZIP を読み込む',permission:'上記の配布元に接続し、ディスク容量を使用します。ダウンロードを選ぶか、お持ちの ZIP を読み込んでください。',cancel:'インストールを中止',search:'検索を始める',titles:'希望するタイトル言語',collect:'検索に使う言語を選んでください。',consent:'収集中はバックグラウンドで DLsite に接続します。数時間かかる場合があります。',whileCollecting:'DLFilter を開いたまま、収集中も既存のタイトルで検索できます。',start:'保存してバックグラウンド収集',pause:'収集を一時停止',closing:'使用中は起動ウィンドウを開いたままにしてください。閉じるとサーバーは停止しますが、収集済みタイトルは保存されます。',back:'検索に戻る',settings:'カタログ設定',idle:'ダウンロードするか、検索用カタログ ZIP を選んでください。',running:'処理中',complete:'完了',error:'完了できませんでした。詳細を確認して再試行してください。',cancelled:'中止しました。後で再試行できます。',paused:'一時停止中。収集済みタイトルは保存済みです。',download_phase:'カタログをダウンロード中',extract:'カタログの確認・展開中',prepare:'検索索引を準備中',ready:'カタログの準備完了',processed:'処理済み',added:'追加タイトル',remaining:'残り',connection:'DLFilter に接続できません。起動ウィンドウを開いて再試行してください。',saved:'設定を保存しました。カタログの準備後に収集を開始します。',size:'ダウンロードサイズ',unknown:'開始時に表示',retry:'再試行',details:'詳細',background:'タイトルをバックグラウンド収集中',title_complete:'このカタログの選択言語は収集済みです。',title_idle:'タイトル収集は実行されていません。',title_problem:'タイトル収集の確認が必要です',title_paused:'タイトル収集を一時停止中'},
        zh_TW:{interface:'介面語言',theme:'淺色 / 深色',catalogue:'作品目錄',coverage:'支援 RJ、BJ、VJ。實際收錄作品與翻譯標題取決於安裝的目錄。',destination:'儲存至',source:'下載來源',download:'下載目錄',import:'匯入目錄 ZIP',permission:'下載會連線至上述來源並使用磁碟空間。選擇下載繼續，或匯入已有的 ZIP。',cancel:'取消安裝',search:'開始搜尋',titles:'偏好的標題語言',collect:'選擇你用來搜尋的語言。',consent:'收集期間會在背景連線至 DLsite，可能需要數小時。',whileCollecting:'請保持 DLFilter 開啟，期間可使用現有標題搜尋。',start:'儲存並在背景收集',pause:'暫停收集',closing:'使用時請保持啟動視窗開啟。關閉視窗會停止伺服器；已收集的標題會保留。',back:'返回搜尋',settings:'目錄設定',idle:'選擇下載或匯入搜尋用目錄 ZIP。',running:'處理中',complete:'完成',error:'無法完成。請查看詳細資訊後重試。',cancelled:'已取消，可稍後重試。',paused:'已暫停；已完成的標題已儲存。',download_phase:'正在下載目錄',extract:'正在檢查並解壓縮目錄',prepare:'正在準備搜尋索引',ready:'目錄已就緒',processed:'已處理',added:'新增標題',remaining:'剩餘',connection:'無法連線至 DLFilter。請保持啟動視窗開啟後重試。',saved:'已儲存偏好。目錄就緒後開始收集。',size:'下載大小',unknown:'下載開始時顯示',retry:'重試',details:'詳細資訊',background:'正在背景收集標題',title_complete:'此目錄所選語言的標題已收集完畢。',title_idle:'目前沒有收集標題。',title_problem:'標題收集需要處理',title_paused:'標題收集已暫停'},
        zh_CN:{interface:'界面语言',theme:'浅色 / 深色',catalogue:'作品目录',coverage:'支持 RJ、BJ、VJ。实际收录作品与翻译标题取决于安装的目录。',destination:'保存至',source:'下载来源',download:'下载目录',import:'导入目录 ZIP',permission:'下载会连接至上述来源并使用磁盘空间。选择下载继续，或导入已有的 ZIP。',cancel:'取消安装',search:'开始搜索',titles:'偏好的标题语言',collect:'选择你用来搜索的语言。',consent:'收集期间会在后台连接至 DLsite，可能需要数小时。',whileCollecting:'请保持 DLFilter 开启，期间可使用现有标题搜索。',start:'保存并在后台收集',pause:'暂停收集',closing:'使用时请保持启动窗口开启。关闭窗口会停止服务器；已收集的标题会保留。',back:'返回搜索',settings:'目录设置',idle:'选择下载或导入搜索用目录 ZIP。',running:'处理中',complete:'完成',error:'无法完成。请查看详细信息后重试。',cancelled:'已取消，可稍后重试。',paused:'已暂停；已完成的标题已保存。',download_phase:'正在下载目录',extract:'正在检查并解压目录',prepare:'正在准备搜索索引',ready:'目录已就绪',processed:'已处理',added:'新增标题',remaining:'剩余',connection:'无法连接至 DLFilter。请保持启动窗口开启后重试。',saved:'已保存偏好。目录就绪后开始收集。',size:'下载大小',unknown:'下载开始时显示',retry:'重试',details:'详细信息',background:'正在后台收集标题',title_complete:'此目录所选语言的标题已收集完毕。',title_idle:'目前没有收集标题。',title_problem:'标题收集需要处理',title_paused:'标题收集已暂停'}
    };
    const searchNotices = {
        en_US: {
            missing: 'No catalogue is installed. Download or import one to enable search.',
            preparing: 'Preparing the catalogue. Search will be available when it is ready.'
        },
        ja_JP: {
            missing: 'カタログがありません。検索するにはカタログをダウンロードまたはインポートしてください。',
            preparing: 'カタログを準備しています。準備が完了すると検索できます。'
        },
        zh_CN: {
            missing: '尚未安装目录。请下载或导入目录以启用搜索。',
            preparing: '正在准备目录，完成后即可搜索。'
        },
        zh_TW: {
            missing: '尚未安裝目錄。請下載或匯入目錄以啟用搜尋。',
            preparing: '正在準備目錄，完成後即可搜尋。'
        }
    };
    let locale='en_US', token='', latest=null, initialized=false, statusRequest;
    const el=id=>document.getElementById(id), text=key=>texts[locale]?.[key]||english[key]||key;
    const dialog=el('catalogue-dialog');
    function translate(){
        const lang=document.documentElement.lang.replace('-','_');
        locale=Object.hasOwn(texts,lang)?lang:'en_US';
        dialog.querySelectorAll('[data-i18n]').forEach(e=>message(e,text(e.dataset.i18n)));
        if(latest)render(latest);
    }
    function message(e,value){if(e&&e.textContent!==value)e.textContent=value;}
    function format(job){if(job.state==='running')return `${text(job.phase==='download'?'download_phase':job.phase)||text('running')} · ${['download','import'].includes(job.phase)?(job.done/1048576).toFixed(1)+' MB':job.done.toLocaleString()} / ${job.total?(job.total/1048576).toFixed(1)+' MB':text('unknown')}`;return text(job.state||'idle');}
    let reviewAction = false;
    let reviewError = '';
    let updatePreview = null, updateBusy = false, updateError = "";
    const formatProgress = (template, values) => template.replace(/\{(\w+)\}/g, (_, key) =>
        new Intl.NumberFormat(locale.replace('_', '-')).format(values[key] || 0));
    function renderUpdate(s) {
        const words = catalogueUpdateLabels[locale] || catalogueUpdateLabels.en_US;
        const job = s.catalogue_update || {};
        const running = job.state === 'running';
        const paused = job.state === 'paused' || job.state === 'error';
        const blocked = s.titles.state === 'running' || s.reviewer_tags?.state === 'running';
        el('setup-update').hidden = !s.ready;
        for (const [id, key] of Object.entries({check:'check', 'backfill-label':'backfill',
            'from-label':'from', 'to-label':'to', 'sources-label':'sources', preview:'preview'})) {
            message(el('setup-update-' + id), words[key]);
        }
        el('setup-update-check').disabled = running || paused || updateBusy;
        el('setup-update-preview').disabled = running || paused || updateBusy;
        const ranges = running || paused ? job.ranges : updatePreview?.ranges || job.ranges;
        const list = el('setup-update-ranges');
        const summary = (ranges || []).map(r => r.source + ' · ' + r.start + ' – ' + r.end +
            (r.covered_through ? ' · ' + words.through + ' ' + r.covered_through : '') + (r.inferred ? ' (' + words.inferred + ')' : ''));
        if (JSON.stringify(summary) !== list.dataset.ranges) {
            list.dataset.ranges = JSON.stringify(summary);
            list.replaceChildren(...summary.map(value => Object.assign(document.createElement('li'), {textContent:value})));
        }
        const bar = el('setup-update-progress');
        bar.hidden = !job.total || (!running && !paused && job.state !== 'complete');
        bar.max = job.total || 1; bar.value = job.done || 0;
        bar.setAttribute('aria-label', words.check);
        const button = el('setup-update-action');
        button.hidden = !(running || paused || updatePreview?.ranges.length);
        button.disabled = updateBusy || (!running && blocked);
        message(button, running ? words.pause : paused ? words.resume : words.start);
        const discard = el('setup-update-discard');
        discard.hidden = running || !job.can_discard;
        discard.disabled = updateBusy;
        message(discard, words.discard);
        const status = updateError || job.message ||
            (running ? (job.phase === 'preparing' ? words.preparing : formatProgress(words.progress, job)) :
             paused ? (reviewerLabels[locale] || reviewerLabels.en_US).paused :
             updatePreview ? (updatePreview.ranges.length ? formatProgress(words.estimate, {total:updatePreview.total}) : words.current) :
             words[job.state] || '');
        message(el('setup-update-status'), status);
    }
    async function updateRequest(route, options) {
        if (updateBusy || !latest?.ready) return;
        updateBusy = true; updateError = '';
        renderUpdate(latest);
        try {
            const response = await fetch('/api/setup/catalogue-update/' + route, {
                method:'POST', headers:{'Content-Type':'application/json','x-dlfilter-token':token}, body:JSON.stringify(options)
            });
            const result = await response.json();
            if (!response.ok) throw new Error(result.message || text('error'));
            if (route === 'check') {
                const total = result.ranges.reduce((sum,r) => sum + Math.round((Date.parse(r.end)-Date.parse(r.start))/86400000)+1,0);
                updatePreview = {options, ranges:result.ranges, total};
            } else updatePreview = null;
            await pollAfterAction();
        } catch (error) { updateError = error.message; }
        finally { updateBusy = false; renderUpdate(latest); }
    }
    el('setup-update-check').onclick = () => updateRequest('check', {});
    el('setup-update-preview').onclick = () => {
        const start = el('setup-update-from').value, end = el('setup-update-to').value;
        const sources = [...dialog.querySelectorAll('[name="update-source"]:checked')].map(box => box.value);
        if (start && end && sources.length) updateRequest('check', {start,end,sources});
        else { updateError = catalogueUpdateLabels[locale].invalidRange; renderUpdate(latest); }
    };
    el('setup-update-action').onclick = () => updateRequest(
        latest?.catalogue_update?.state === 'running' ? 'pause' : 'start', updatePreview?.options || {});
    el('setup-update-discard').onclick = () => {
        if (confirm(catalogueUpdateLabels[locale].discardConfirm)) updateRequest('discard', {});
    };
    function renderReviews(s) {
        const job = s.reviewer_tags;
        const labels = reviewerLabels[locale] || reviewerLabels.en_US;
        const button = el('setup-review-action');
        message(el('setup-review-heading'), labels.heading);
        const words = catalogueUpdateLabels[locale] || catalogueUpdateLabels.en_US;
        message(el('setup-review-intro'), words.intro);
        const running = job?.state === 'running';
        const canResume = job?.state === 'paused' || job?.state === 'error';
        const titleBusy = s.titles.state === 'running' || s.catalogue_update?.state === 'running';
        button.disabled = !s.ready || titleBusy || reviewAction || job?.pausing;
        message(button, running ? labels.pause : canResume ? labels.resume : job?.failed && job?.eligible - job?.checked === job?.failed ? words.retry : words.collect);
        const overall = el('setup-review-overall');
        const progressLabel = formatProgress(words.overall, {...job, remaining:(job?.eligible || 0)-(job?.checked || 0)});
        overall.hidden = !s.ready || !job?.eligible;
        overall.max = job?.eligible || 1;
        overall.value = job?.checked || 0;
        overall.setAttribute('aria-label', progressLabel);
        message(el('setup-review-coverage'), s.ready && job ? progressLabel + ' · ' + formatProgress(labels.coverage,
            {with:job.with_tags, without:job.without_tags, failed:job.failed}) : '');
        const status = !s.ready ? labels.noCatalogue : titleBusy ? labels.busy : job?.pausing ? labels.pausing :
            running ? text('running') : job?.state === 'complete' ? words.collected : job?.state === 'partial' ? words.partial : labels[job?.state] || '';
        message(el('setup-review-status'), reviewError ? labels.error : status);
        const detail = reviewError || job?.message;
        el('setup-review-details').hidden = !detail;
        message(el('setup-review-message'), detail || '');
    }
    function render(s){
        renderReviews(s);
        renderUpdate(s);
        el('catalogue-search-notice').hidden = s.ready;
        if (!s.ready) {
            const status = s.installation.state === 'running' ? 'preparing' : 'missing';
            message(el('catalogue-search-notice-message'), searchNotices[locale][status]);
            message(el('catalogue-search-notice-open'), text('settings'));
        }
        {
            const button=el('catalogue-download-button'), dialog=el('catalogue-dialog');
            const label=s.titles.state==='running'?text('background'):text('settings');
            button.title=button.ariaLabel=label; dialog.ariaLabel=text('settings');
            el('catalogue-close').ariaLabel=({ja_JP:'閉じる',zh_TW:'關閉',zh_CN:'关闭'})[locale]||'Close';
            if(!initialized){

                waitingForCatalogue=!s.ready || document.documentElement.hasAttribute('data-awaiting-catalogue');
                if(new URLSearchParams(location.search).has('catalogue') || (!s.ready && s.installation.phase!=='prepare')) openDialog();
            }
            if(waitingForCatalogue && s.ready && !dialog.open) location.replace('/');
        }
        message(el('setup-destination'),s.destination);message(el('setup-source'),s.source);
        el('setup-install-actions').hidden=s.ready;
        el('setup-download').disabled=s.installation.state==='running';el('setup-file').disabled=s.installation.state==='running';
        el('setup-cancel').hidden=s.installation.state!=='running'||s.installation.phase==='prepare';
        el('setup-install-status').classList.toggle('catalogue-ready',s.ready);
        message(el('setup-install-status'),s.ready?text('ready'):format(s.installation));
        const progress=el('setup-progress');progress.hidden=s.ready||s.installation.state!=='running';
        if(s.installation.total){progress.max=s.installation.total;progress.value=s.installation.done;}else progress.removeAttribute('value');
        message(el('setup-error'),s.installation.message?`${text('error')} ${text('details')}: ${s.installation.message}`:'');
        const j=s.titles;
        message(el('setup-title-status'),j.state==='running'?`${text('background')} · ${text('processed')}: ${j.done}/${j.total} · ${text('remaining')}: ${Math.max(0,j.total-j.done)} · ${text('added')}: ${j.added}`:j.state==='complete'?text('title_complete'):j.state?`${text(j.state)} ${j.message||''}`:s.preferences.enabled?text('saved'):text('title_idle'));
        document.querySelectorAll('[name=title-language]').forEach(e=>e.disabled=j.state==='running');
        const running=j.state==='running', paused=j.state==='paused';
        const button=el('setup-titles-start');
        const busy=Boolean(collectionRequest) || (running && !s.preferences.enabled);
        const words=collectionWords[locale] || collectionWords.en_US;
        if(!initialized){document.querySelectorAll('[name=title-language]').forEach(e=>e.checked=s.preferences.languages.length?s.preferences.languages.includes(e.value):({en_US:'ENG',zh_TW:'CHI_HANT',zh_CN:'CHI_HANS'}[locale]===e.value));initialized=true;}
        button.disabled=busy || s.catalogue_update?.state === 'running' || s.reviewer_tags?.state === 'running' || (!running && !dialog.querySelector('[name="title-language"]:checked'));
        button.classList.toggle('pause',running);
        button.classList.toggle('loading',busy);
        button.setAttribute('aria-busy',String(busy));
        button.textContent=words[running?1:paused?2:0];
        el('setup-terminate').hidden=!paused;
        el('setup-terminate').disabled=busy;
        el('setup-terminate').textContent=words[3];

    }
    function poll() {
        if (!statusRequest) {
            statusRequest = fetch('/api/setup/status').then(async response => {
                if (!response.ok) return;
                const previous = latest;
                latest = await response.json();
                token = latest.token;
                translate();
                if (previous && previous.catalogue_revision !== latest.catalogue_revision) {
                    window.dispatchEvent(new Event('dlfilter:catalogue-updated'));
                }
            }).catch(() => message(el('setup-error'), text('connection')))
                .finally(() => { statusRequest = null; });
        }
        return statusRequest;
    }
    async function pollAfterAction() {
        if (statusRequest) await statusRequest;
        await poll();
    }
    async function action(path,body){
        try {
            const r=await fetch('/api/setup/'+path,{method:'POST',headers:{'x-dlfilter-token':token,...(body instanceof FormData?{}:{'content-type':'application/json'})},body:body instanceof FormData?body:body?JSON.stringify(body):undefined});
            const result=await r.json();
            if(!r.ok)throw new Error(result.message||text('error'));
            await pollAfterAction();
            return true;
        } catch(e) {
            message(el('setup-error'),e.message);
            return false;
        }
    }
    const collectionWords={
        en_US:['Start collection','Pause','Resume','Terminate','Discard only titles and lookup progress from this collection? Your catalogue and earlier titles will be kept.'],
        ja_JP:['収集を開始','一時停止','再開','終了','今回収集したタイトルと進捗のみを削除しますか？'],
        zh_CN:['开始收集','暂停','继续','终止','仅删除本次收集的标题和进度？'],
        zh_TW:['開始收集','暫停','繼續','終止','僅刪除本次收集的標題和進度？']
    };
    let collectionRequest='';
    async function collectionAction(path,body){
        if(collectionRequest || !latest)return;
        collectionRequest=path;
        render(latest);
        try{
            await Promise.all([action(path,body),new Promise(resolve=>setTimeout(resolve,200))]);
        }finally{collectionRequest=''; render(latest);}
    }
        el('setup-download').onclick=()=>action('download');
        el('setup-file').onchange=e=>{if(e.target.files[0]){const body=new FormData();body.append('catalogue',e.target.files[0]);action('import',body);}e.target.value='';};
        el('setup-cancel').onclick=()=>action('cancel');
        dialog.addEventListener('change', event => {
            if (latest && event.target.name === 'title-language') render(latest);
        });
        el('setup-titles-start').onclick=()=>{
            const running=latest?.titles.state==='running';
            collectionAction(running?'titles/pause':'titles',running?undefined:{languages:[...document.querySelectorAll('[name=title-language]:checked')].map(e=>e.value),enabled:true});
        };
        el('setup-terminate').onclick=()=>{
            if(confirm((collectionWords[locale]||collectionWords.en_US)[4])) collectionAction('titles/terminate');
        };

        el('setup-review-action').onclick = async () => {
            if (reviewAction || !latest?.ready) return;
            reviewAction = true;
            reviewError = '';
            renderReviews(latest);
            const route = latest.reviewer_tags?.state === 'running' ? 'pause' : 'start';
            try {
                const response = await fetch('/api/setup/reviewer-tags/' + route, {
                    method: 'POST', headers: {'x-dlfilter-token': token}
                });
                if (!response.ok) throw new Error((await response.json()).message || text('error'));
                await pollAfterAction();
            } catch (error) {
                reviewError = error.message;
            } finally {
                reviewAction = false;
                renderReviews(latest);
            }
        };
        el('catalogue-download-button').onclick=openDialog;
        el('catalogue-search-notice-open').onclick=openDialog;
        el('catalogue-close').onclick=closeDialog;
        dialog.oncancel=event=>{event.preventDefault();closeDialog();};
        dialog.onclick=event=>{
            const box=dialog.getBoundingClientRect();
            if(event.target===dialog && (event.clientX<box.left || event.clientX>box.right || event.clientY<box.top || event.clientY>box.bottom)) closeDialog();
        };
        dialog.onclose=()=>{
            el('catalogue-download-button').focus();
            if(waitingForCatalogue && latest?.ready) location.replace('/');
        };
    let waitingForCatalogue=false;
    let closing=false;
    async function closeDialog(){
        if(closing || !dialog.open)return;
        closing=true;
        const motion=dialog.getAnimations({subtree:true}).filter(animation=>
            animation.animationName==='catalogue-open' || animation.animationName==='catalogue-dim');
        for(const animation of motion)animation.reverse();
        await Promise.allSettled(motion.map(animation=>animation.finished));
        dialog.close();
        closing=false;
    }
    function openDialog(){dialog.showModal();poll();}
    new MutationObserver(translate).observe(document.documentElement,{attributes:true,attributeFilter:['lang']});
    translate();poll();
    setInterval(() => {
        if (!latest || dialog.open || [latest.installation,latest.titles,latest.reviewer_tags,latest.catalogue_update]
            .some(job => job?.state === 'running')) poll();
    },1500);
})();
