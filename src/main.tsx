import React, { Suspense, lazy } from 'react';
import ReactDOM from 'react-dom/client';
import './styles.css';
import './styles/drivers-updater.css';
import './styles/tray-panel.css';

// Тема по умолчанию до загрузки настроек — тёмная, чтобы не было белой вспышки.
document.documentElement.dataset.theme = 'dark';
document.documentElement.dataset.palette = 'obsidian';
document.documentElement.dataset.mica = 'true';
document.documentElement.dataset.backdrop = 'mica';

// Окно панели трея открывается с URL .../index.html#tray.
const isTrayPanel = window.location.hash === '#tray';
if (isTrayPanel) {
  document.documentElement.classList.add('tray-panel-window');
  document.documentElement.dataset.mica = 'false';
  document.documentElement.dataset.backdrop = 'none';
}

// Отключаем контекстное меню WebView (ПКМ): в приложении нет браузерных действий
// «Назад», «Обновить», «Сохранить как», «Печать». В текстовых полях и блоках кода
// оставляем нативное меню, чтобы работали «Копировать» и «Вставить».
document.addEventListener('contextmenu', (event) => {
  const target = event.target as HTMLElement | null;
  if (target?.closest('input, textarea, [contenteditable="true"], .code-block')) return;
  event.preventDefault();
});

// Разделяем бандлы окон: панель трея не должна загружать и парсить код главного окна.
const App = lazy(() => import('./App'));
const TrayPanel = lazy(() => import('./components/TrayPanel'));

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <Suspense fallback={null}>
      {isTrayPanel ? <TrayPanel /> : <App />}
    </Suspense>
  </React.StrictMode>,
);
