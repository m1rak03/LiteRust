const { chromium } = require('playwright');
const assert = require('node:assert/strict');
const fs = require('node:fs');

(async () => {
  const browser = await chromium.launch({
    headless: true, executablePath: process.env.LITERUST_TEST_BROWSER_EXECUTABLE || undefined,
  });
  try {
    const page = await browser.newPage({viewport:{width:390,height:108}});
    await page.setContent(fs.readFileSync('ui/toolbar.html','utf8')
      .replace('/* APPEARANCE_SCRIPT */',fs.readFileSync('ui/appearance.js','utf8')));
    const prompt = {window:'18446744073709551615',serial:'9007199254740993',
      title:'<img src=x onerror=alert(1)>',text:'Не удалось проверить, есть ли несохранённые данные.',keep:'Оставить',close:'Закрыть вкладку'};
    const open = args => page.evaluate(prompt => {
      window.sent ||= [];
      window.ipc={postMessage:json=>window.sent.push(JSON.parse(json))};
      window.smartClosePrompt?.(prompt);
    },args);
    const replies = () => page.evaluate(()=>window.sent.filter(m=>m.action==='smart_close_decision'));
    const dialog = page.locator('#smart-close-dialog');
    await open(prompt);
    assert.equal(await dialog.count(),1);
    assert.equal(await dialog.isVisible(),true);
    assert.equal(await page.locator('#smart-close-title').textContent(),prompt.title);
    assert.equal(await dialog.locator('img').count(),0);
    assert.equal(await page.evaluate(()=>document.activeElement.id),'smart-close-keep');
    for(const id of ['smart-close-keep','smart-close-confirm']){
      const r=await page.locator('#'+id).boundingBox();
      assert.ok(r&&r.y>=0&&r.y+r.height<=108&&r.x>=0&&r.x+r.width<=390,id);
    }
    await page.keyboard.press('Escape');
    assert.deepEqual(await replies(),[{action:'smart_close_decision',window:prompt.window,serial:prompt.serial,close:false}]);
    assert.equal(await dialog.isVisible(),false);
    const next={...prompt,serial:'9007199254740994',text:'Data was entered. Close only this tab?',keep:'Keep',close:'Close tab'};
    await open(next);
    await page.locator('#smart-close-confirm').click();
    await page.evaluate(()=>document.getElementById('smart-close-confirm').click());
    assert.deepEqual((await replies()).slice(1),[{action:'smart_close_decision',window:next.window,serial:next.serial,close:true}]);
    await open({...next,serial:'5'});
    await page.evaluate(()=>window.smartCloseDismiss?.());
    await page.evaluate(()=>document.getElementById('smart-close-confirm').click());
    assert.equal((await replies()).length,2);
    assert.equal(await dialog.isVisible(),false);
    console.log('PASS: RU/EN in 390x108 toolbar, literal tab title, default Keep/Escape, exact u64 strings, click once, host invalidation no approval');
  } finally { await browser.close(); }
})().catch(err=>{console.error(err);process.exitCode=1;});
