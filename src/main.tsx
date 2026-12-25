import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import './styles.css';
import './styles/drivers-updater.css';

// Тема по умолчанию до загрузки настроек — тёмная, чтобы не было белой вспышки.
document.documentElement.dataset.theme = 'dark';
document.documentElement.dataset.palette = 'obsidian';
document.documentElement.dataset.mica = 'true';
document.documentElement.dataset.backdrop = 'mica';

// Отключаем контекстное меню WebView (ПКМ): в приложении нет браузерных действий
// «Назад», «Обновить», «Сохранить как», «Печать». В текстовых полях и блоках кода
// оставляем нативное меню, чтобы работали «Копировать» и «Вставить».
document.addEventListener('contextmenu', (event) => {
  const target = event.target as HTMLElement | null;
  if (target?.closest('input, textarea, [contenteditable="true"], .code-block')) return;
  event.preventDefault();
});

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
