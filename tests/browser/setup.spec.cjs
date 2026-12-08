const { test, expect } = require('@playwright/test');
const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),net=require('node:net'),cp=require('node:child_process');
let folder, server, url, archive, log;
test.beforeAll(async()=>{
    folder=fs.mkdtempSync(path.join(os.tmpdir(),'dlfilter-setup-browser-'));
    archive=path.join(folder,'serving.zip');
    const python=path.resolve(process.platform==='win32'?'.venv/Scripts/python.exe':'.venv/bin/python');
    cp.execFileSync(python,['tests/setup_fixture.py',archive]);
    const socket=net.createServer();await new Promise(r=>socket.listen(0,'127.0.0.1',r));const port=socket.address().port;await new Promise(r=>socket.close(r));
    url=`http://127.0.0.1:${port}`;
    log=fs.openSync(path.join(folder,'server.log'),'w');
    server=cp.spawn(path.resolve(process.platform==='win32'?'target/release/dlfilter.exe':'target/release/dlfilter'),['serve'],{env:{...process.env,DLFILTER_HOST:'127.0.0.1',DLFILTER_PORT:String(port),DLFILTER_DATA_DIR:path.join(folder,'data'),DLFILTER_CACHE_DIR:path.join(folder,'cache'),DLFILTER_PRESETS_DIR:path.join(folder,'presets')},stdio:['ignore',log,log]});
    for(let i=0;i<200;i++){try{if((await fetch(url+'/api/setup/status')).ok)return;}catch(_){}await new Promise(r=>setTimeout(r,50));}
    throw new Error(fs.readFileSync(path.join(folder,'server.log'),'utf8'));
});
test.afterAll(async()=>{if(server){server.kill();await new Promise(r=>server.once('exit',r));}if(log)fs.closeSync(log);fs.rmSync(folder,{recursive:true,force:true});});

test('first-time setup languages, themes, import and background settings',async({page})=>{
    const errors=[];page.on('pageerror',e=>errors.push(e.message));
    await page.goto(url);
    const dialog=page.locator('#catalogue-dialog');
    await expect(dialog).toBeVisible();
    await expect(dialog).toHaveCSS('animation-name','catalogue-open');
    expect(await dialog.evaluate(d=>getComputedStyle(d,'::backdrop').animationName)).toBe('catalogue-dim');
    await page.emulateMedia({reducedMotion:'reduce'});
    await expect(dialog).toHaveCSS('animation-name','none');
    await page.emulateMedia({reducedMotion:'no-preference'});
    await page.locator('#catalogue-close').click();
    await expect(dialog).toBeHidden();
    const notice = page.locator('#catalogue-search-notice');
    await expect(notice).toContainText('No catalogue is installed');
    await expect(page.locator('#search-btn')).toBeDisabled();
    await notice.getByRole('button', {name:'Catalogue settings'}).click();
    await expect(dialog).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(dialog).toBeHidden();
    await page.locator('#catalogue-download-button').click();
    await page.mouse.click(2,2);
    await expect(dialog).toBeHidden();
    await page.locator('#catalogue-download-button').click();
    await expect(dialog.locator('#setup-destination')).toContainText('data');
    for(const width of [1280,390]){
        await page.setViewportSize({width,height:900});
        for(const heading of ['カタログ','作品目錄','作品目录','Catalogue']){
            await page.locator('#catalogue-close').click();
            await page.locator('#lang-toggle').click();
            await page.locator('#dark-toggle').click();
            await page.locator('#catalogue-download-button').click();
            await expect(dialog.locator('#catalogue-heading')).toHaveText(heading);
            await expect(dialog.locator('iframe, #setup-language, #setup-theme, footer')).toHaveCount(0);
            expect(await dialog.evaluate(d=>getComputedStyle(d).backgroundColor===getComputedStyle(document.querySelector('#search-panel')).backgroundColor)).toBe(true);
        }
    }
    for (const checkbox of await dialog.locator('[name=title-language]').all()) await checkbox.uncheck();
    await expect(dialog.locator('#setup-titles-start')).toBeDisabled();
    await dialog.locator('[name=title-language][value=ENG]').check();
    await expect(dialog.locator('#setup-titles-start')).toBeEnabled();
    await dialog.locator('#setup-titles-start').click();
    await expect(dialog.locator('#setup-title-status')).toContainText('Preferences saved');
    await page.screenshot({path:'/tmp/dlfilter-setup-mobile.png',fullPage:true});
    await dialog.locator('#setup-file').setInputFiles(archive);
    await expect(dialog.locator('#setup-install-status')).toHaveText('Catalogue ready',{timeout:20000});
    await expect(dialog.locator('#setup-title-status')).toContainText('up to date');
    const reviews = dialog.locator('#setup-review-action');
    await expect(reviews).toHaveText('Start collection');
    await expect(reviews).toBeEnabled();
    await dialog.getByRole('button', { name: 'Check for catalogue updates' }).click();
    await expect(dialog.locator('#setup-update-ranges li')).toHaveCount(4);
    await expect(dialog.getByRole('button', { name: 'Start update' })).toBeEnabled();
    await expect(dialog.locator('#setup-review-coverage')).toContainText('With tags: 0 · Without tags: 0 · Failed: 0');
    await reviews.click();
    // The fixture has no reviewed works with uncollected tags, so this batch
    // completes locally without contacting DLsite.
    await expect(dialog.locator('#setup-review-status')).toHaveText('Collection complete.');
    await page.locator('#catalogue-close').click();
    await expect(page.locator('#copy-tags-btn')).toBeEnabled();
    await expect(notice).toBeHidden();
    await expect(page.locator('#catalogue-download-button')).toHaveAccessibleName('Catalogue settings');
    await page.locator('#catalog-query').fill('magic');await page.locator('#search-btn').click();
    await expect(page.locator('#catalog-card-container .catalog-card').first()).toBeVisible();
    await page.locator('#catalogue-download-button').click();
    await expect(dialog.locator('[name=title-language][value=ENG]')).toBeChecked();
    expect(errors).toEqual([]);
});
