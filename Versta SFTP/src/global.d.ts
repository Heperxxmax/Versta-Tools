import type { SftpApi } from './bridge';

declare global {
  interface Window {
    sftpApi: SftpApi;
  }
}

export {};
