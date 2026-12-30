import { createContext, useContext, useEffect, useLayoutEffect, useMemo, useState, type ReactNode } from 'react';
import { getTheme, resolveThemeId, themes, themeVariables } from './themes';
import type { ThemeDefinition } from '../../shared/types';

interface ThemeContextValue {
  theme: ThemeDefinition;
  themeId: string;
  setThemeId: (id: string) => Promise<void>;
  availableThemes: ThemeDefinition[];
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

function applyThemeVars(theme: ThemeDefinition) {
  const root = document.documentElement;
  root.dataset.themeMode = theme.isDark ? 'dark' : 'light';
  for (const [property, value] of Object.entries(themeVariables(theme))) {
    root.style.setProperty(property, value);
  }
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [themeId, setThemeIdState] = useState('black');
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    window.sftpApi.theme.get().then((stored) => {
      // Resolve legacy ids so the picker's value matches an option.
      const id = resolveThemeId(stored);
      setThemeIdState(id);
    }).catch((error) => console.error('Could not load the saved theme.', error))
      .finally(() => setLoaded(true));
  }, []);

  const theme = useMemo(() => getTheme(themeId), [themeId]);

  useLayoutEffect(() => {
    applyThemeVars(theme);
  }, [theme]);

  const setThemeId = async (id: string) => {
    await window.sftpApi.theme.set(id);
    setThemeIdState(id);
  };

  if (!loaded) return null;

  return (
    <ThemeContext.Provider value={{ theme, themeId, setThemeId, availableThemes: themes }}>
      {children}
    </ThemeContext.Provider>
  );
}

export function useTheme(): ThemeContextValue {
  const ctx = useContext(ThemeContext);
  if (!ctx) throw new Error('useTheme must be used within ThemeProvider');
  return ctx;
}
