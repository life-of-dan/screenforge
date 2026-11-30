import { ISSUES_URL } from './siteLinks';

export type FeedbackReportType = 'bug' | 'idea' | 'help';

// Browsers and GitHub cut off very long addresses; the rest can be typed on the page.
const MAX_BODY_LENGTH = 4000;

/**
 * The address of a new GitHub issue, filled in. It opens in the browser, where the user sees
 * everything it says and decides whether to post it: the app itself sends nothing.
 */
export function buildFeedbackIssueUrl(feedback: {
  reportType: FeedbackReportType;
  message: string;
  appVersion: string;
  platform: string;
}): string {
  const message = feedback.message.trim();
  const title = message.split('\n')[0].slice(0, 80);
  const body = `${message.slice(0, MAX_BODY_LENGTH)}\n\n---\nScreenforge ${feedback.appVersion} on ${feedback.platform}`;
  const params = new URLSearchParams({ title: `[${feedback.reportType}] ${title}`, body });
  return `${ISSUES_URL}/new?${params.toString()}`;
}
