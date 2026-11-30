import { describe, expect, it } from 'vitest';
import { buildFeedbackIssueUrl } from './feedbackIssue';

const build = (message: string) =>
  new URL(
    buildFeedbackIssueUrl({ reportType: 'bug', message, appVersion: '1.0.0', platform: 'Linux' }),
  );

describe('buildFeedbackIssueUrl', () => {
  it('fills in the title and body of a new issue', () => {
    const url = build('Zoom jumps & flickers\nOnly at 4K');
    expect(url.pathname.endsWith('/issues/new')).toBe(true);
    expect(url.searchParams.get('title')).toBe('[bug] Zoom jumps & flickers');
    expect(url.searchParams.get('body')).toContain('Only at 4K');
    expect(url.searchParams.get('body')).toContain('Screenforge 1.0.0 on Linux');
  });

  it('keeps the address short enough for a browser', () => {
    expect(build('x'.repeat(50_000)).href.length).toBeLessThan(8000);
  });
});
