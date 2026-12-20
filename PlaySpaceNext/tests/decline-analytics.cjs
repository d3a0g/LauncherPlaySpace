// Existing UI suites use a dedicated temporary profile. Never opt a test
// installation in, and keep the scripts usable on pre-analytics binaries.
module.exports = async function declineAnalytics(page) {
  const footer = page.locator('.statusbar');
  await footer.waitFor({timeout:20000});
  if (!(await footer.innerText()).includes('PlaySpace 2.4.1')) return;
  const read = () => page.evaluate(() => window.__TAURI_INTERNALS__.invoke('analytics_status'));
  const state = await read();
  if (!state.decided) {
    await page.locator('.privacy-dialog').getByRole('button', {name:/^(Decline|Отказаться)$/}).click();
    await page.locator('.privacy-dialog').waitFor({state:'hidden'});
  }
  const after = await read();
  if (after.enabled || after.errors || after.installationId) throw Error('Expected a clean, opt-out test profile');
};
