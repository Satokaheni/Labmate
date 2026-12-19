import { describe, expect, it } from 'vitest';
import { contextMeter, coversText, firstLine, modeLabel, modelPillText, tokensPerSecond, toolTitle } from './labels';

describe('modeLabel', () => {
  it('says each permission mode in plain words', () => {
    expect(modeLabel('read-only')).toBe('Read only');
    expect(modeLabel('workspace-write')).toBe('Workspace write');
    expect(modeLabel('full-access')).toBe('Full access');
  });
});

describe('modelPillText', () => {
  it('shows the model alone at the default budget', () => {
    expect(modelPillText('qwen38-27b', null, true)).toBe('qwen38-27b');
  });

  it('adds the thinking budget when one is chosen', () => {
    expect(modelPillText('qwen38-27b', 512, true)).toBe('qwen38-27b · think 512');
    expect(modelPillText('qwen38-27b', 0, true)).toBe('qwen38-27b · think 0');
  });

  it('leaves the budget out for a model that cannot set one', () => {
    expect(modelPillText('claude', 512, false)).toBe('claude');
  });
});

describe('coversText', () => {
  it('names one shell word', () => {
    expect(coversText('shell', 'cargo')).toBe('any cargo command in this chat');
  });

  it('lists several shell words', () => {
    expect(coversText('shell', 'cargo, grep')).toBe('any cargo or grep command in this chat');
    expect(coversText('shell', 'cargo, rm, curl')).toBe('any cargo, rm or curl command in this chat');
    expect(coversText('shell', 'my tool')).toBe('any my tool command in this chat');
  });

  it('names a tool other than shell', () => {
    expect(coversText('run_tests', 'run_tests')).toBe('every run_tests call in this chat');
  });

  it('means this exact command when nothing wider is offered', () => {
    expect(coversText('shell', null)).toBe('this exact command in this chat');
    expect(coversText('run_tests', null)).toBe('this exact command in this chat');
  });
});

describe('meters', () => {
  it('rounds tokens per second', () => {
    expect(tokensPerSecond(38.4)).toBe('38 tok/s');
  });

  it('reads the context fill from the prompt tokens and the window', () => {
    expect(contextMeter(14300, 65000)).toEqual({ text: 'context 22% of 65k', percent: 22 });
  });

  it('rounds the window down to whole thousands', () => {
    expect(contextMeter(100, 65536)?.text).toBe('context 0% of 65k');
  });

  it('turns to 70% and above', () => {
    expect(contextMeter(45500, 65000)?.percent).toBe(70);
  });

  it('gives nothing when the window is unknown', () => {
    expect(contextMeter(100, 0)).toBeNull();
  });
});

describe('firstLine', () => {
  it('keeps the first line of a queued message', () => {
    expect(firstLine('fix it\nthen test')).toBe('fix it');
    expect(firstLine('  spaced  ')).toBe('spaced');
  });
});

describe('toolTitle', () => {
  it('names what the card is for', () => {
    expect(toolTitle('shell')).toBe('Shell command');
    expect(toolTitle('run_tests')).toBe('Run tests');
    expect(toolTitle('write_file')).toBe('write_file');
  });
});
