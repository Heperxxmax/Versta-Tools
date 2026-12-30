const buttons = [...document.querySelectorAll('[data-tool]')];
const message = document.querySelector('output');
const updateStatus = document.querySelector('#update-status');
let launching = false;

window.__TAURI__.event.listen('suite-update-status', ({ payload }) => {
  updateStatus.textContent = payload;
});

// Keep the local time ranges in sync with Terminal's horizon.
function updateSky() {
  const hour = new Date().getHours();
  let period = 'night';
  if (hour >= 6 && hour < 11) period = 'morning';
  else if (hour >= 11 && hour < 17) period = 'day';
  else if (hour >= 17 && hour < 22) period = 'evening';
  const sky = document.querySelector('.sky');
  if (sky.dataset.period === period) return;
  if (sky.dataset.period) sky.classList.add('changing');
  sky.dataset.period = period;
}

updateSky();
setInterval(updateSky, 60_000);
document.addEventListener('visibilitychange', updateSky);
window.addEventListener('focus', updateSky);

const launcherWindow = window.__TAURI__.window.getCurrentWindow();
document.querySelector('#window-close').onclick = () => launcherWindow.close();
document.querySelector('#window-minimize').onclick = () => launcherWindow.minimize();

for (const button of buttons) {
  button.onclick = async () => {
    if (launching) return;
    launching = true;
    message.textContent = '';
    try {
      await window.__TAURI__.core.invoke('launch', { tool: button.dataset.tool });
      button.blur();
    } catch (error) {
      message.textContent = 'Could not open ' + button.textContent;
      console.error(error);
    } finally {
      launching = false;
    }
  };
}

document.addEventListener('keydown', (event) => {
  const forward = ['ArrowRight', 'ArrowDown'].includes(event.key);
  if (!forward && !['ArrowLeft', 'ArrowUp'].includes(event.key)) return;
  event.preventDefault();
  const index = buttons.indexOf(document.activeElement);
  buttons[index < 0 ? (forward ? 0 : 1) : 1 - index].focus();
});
