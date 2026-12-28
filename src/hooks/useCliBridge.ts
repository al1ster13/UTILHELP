import { useRef } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import { api } from '../lib/api';
import type { AppSettings, CliCommand, LibraryListing, PageId } from '../lib/types';

interface CliBridgeDeps {
  settingsRef: { current: AppSettings | null };
  bootedRef: { current: boolean };
  selfUpdateRef: { current: () => void };
  setLibrary: Dispatch<SetStateAction<LibraryListing>>;
  setLibraryOverride: Dispatch<SetStateAction<string | null>>;
  setPage: Dispatch<SetStateAction<PageId>>;
  setDriverView: Dispatch<SetStateAction<'updater' | 'catalog'>>;
  setDrawerId: Dispatch<SetStateAction<{ kind: 'program' | 'driver'; id: string } | null>>;
  setCatalogPreset: Dispatch<SetStateAction<{ kind: 'program' | 'driver'; status: 'update'; nonce: number } | null>>;
  setUpdateModalOpen: Dispatch<SetStateAction<boolean>>;
  setTrayOpen: Dispatch<SetStateAction<boolean>>;
  pushError: (l: 'ru' | 'en', err: unknown) => void;
}

export function useCliBridge({
  settingsRef,
  bootedRef,
  selfUpdateRef,
  setLibrary,
  setLibraryOverride,
  setPage,
  setDriverView,
  setDrawerId,
  setCatalogPreset,
  setUpdateModalOpen,
  setTrayOpen,
  pushError,
}: CliBridgeDeps) {
  const cliSeenRef = useRef<Map<string, number>>(new Map());

  const handleCli = async (command: CliCommand, fromBootstrap = false) => {
    const l = settingsRef.current?.language ?? 'ru';
    // Одна и та же команда может прийти и событием до окончания bootstrap, и через
    // pending_cli bootstrap. Дублируем только этот случай: повторные CLI-команды
    // после запуска должны выполняться заново.
    if (command.action !== 'show') {
      const key = JSON.stringify(command);
      if (fromBootstrap) {
        if (cliSeenRef.current.has(key)) return;
      } else if (!bootedRef.current) {
        if (cliSeenRef.current.has(key)) return;
        cliSeenRef.current.set(key, Date.now());
      }
    }
    const cliKey = command.action !== 'show' ? JSON.stringify(command) : '';
    try {
      if (command.action === 'open_item') {
        await api.handleCliCommand(command);
        setCatalogPreset(null);
        setUpdateModalOpen(false);
        if (command.kind === 'driver') {
          setDriverView('catalog');
          setPage('drivers');
          setDrawerId({ kind: 'driver', id: command.id });
        } else {
          setPage('programs');
          setDrawerId({ kind: 'program', id: command.id });
        }
      } else if (command.action === 'open_driver_updater') {
        await api.handleCliCommand(command);
        setCatalogPreset(null);
        setUpdateModalOpen(false);
        setDrawerId(null);
        setDriverView('updater');
        setPage('drivers');
      } else if (command.action === 'self_update') {
        await api.handleCliCommand(command);
        selfUpdateRef.current();
      } else if (command.action === 'folder') {
        const listing = await api.handleCliCommand(command);
        setLibrary(listing);
        setLibraryOverride(command.path);
        setPage('library');
      } else if (command.action === 'download') {
        await api.handleCliCommand(command);
        setPage('library');
        setTrayOpen(true);
      }
    } catch (err) {
      if (cliKey) cliSeenRef.current.delete(cliKey);
      pushError(l, err);
    }
  };

  return { handleCli };
}
