import './bridge';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import { ThemeProvider } from './theme/ThemeContext';
import { ToastProvider } from './components/ToastProvider';
import '@fontsource-variable/onest';
import '@fontsource-variable/syne';
import './styles/global.css';
import './styles/ketrix-inspired.css';
import './styles/connections.css';
import './styles/viewers.css';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <ThemeProvider>
      <ToastProvider>
        <App />
      </ToastProvider>
    </ThemeProvider>
  </StrictMode>,
);
