// Plain wording for the names the simulation uses for things. Anything not
// listed here falls back to the simulation's own name with underscores removed,
// so a new activity or preference still shows up sensibly.
import { words, lower, fmt } from './util.js';

const PREFS = {
  comfort: ['Comfort', 'Food, rest, health, shelter and household goods'],
  leisure: ['Leisure', 'Free time, fun and company'],
  wealth: ['Wealth', 'Money and property built up'],
  family: ['Family', 'How their household and close kin are faring'],
  community: ['Community', 'How friends, neighbours and the town are faring'],
  autonomy: ['Autonomy', 'Not being commanded, forbidden or watched'],
  fairness: ['Fairness', 'Dislike of inequality and of rules that treat people unequally'],
  security: ['Security', 'Dislike of crime, disorder and danger'],
  continuity: ['Continuity', 'Dislike of change from the customs and rules they know'],
  esteem: ['Esteem', 'Standing in the eyes of others'],
  risk: ['Risk-taking', 'Willingness to gamble on uncertain outcomes', 'cautious', 'bold'],
  patience: ['Patience', 'Weight placed on the future against today', 'lives for today', 'plans ahead'],
  conformity: ['Conformity', 'Pull toward what others do and what authority asks', 'independent', 'conforming'],
  diligence: ['Diligence', 'Willingness to work', 'work-shy', 'hard-working'],
  temperance: ['Temperance', 'Restraint with drink and other indulgences', 'indulgent', 'restrained'],
  sociability: ['Sociability', 'Appetite for company', 'solitary', 'gregarious'],
};
export const prefLabel = (name) => (PREFS[name] ? PREFS[name][0] : words(name));
export const prefHint = (name) => (PREFS[name] ? PREFS[name][1] : '');
export const prefPoles = (name) => (PREFS[name] && PREFS[name][2] ? [PREFS[name][2], PREFS[name][3]] : ['low', 'high']);

const ACTIVITY = {
  idle: 'idle', travel: 'walking', sleep: 'asleep', eat: 'eating', work: 'working', patrol: 'on patrol', school: 'at school', shop: 'shopping',
  tavern: 'at the tavern', visit: 'visiting', host: 'hosting', stroll: 'strolling', play: 'playing', garden: 'gardening', home: 'at home', chapel: 'at chapel',
  protest: 'protesting', vote: 'voting', apply: 'looking for work', treatment: 'being treated', forage: 'foraging', beg: 'begging', steal: 'stealing',
  corvee: 'doing public labour', attend: 'attending', jailed: 'in jail', campaign: 'campaigning', rebel: 'in revolt', leaving: 'leaving town',
};
export const activityLabel = (name) => ACTIVITY[name] || lower(name);

const PLACE_KIND = {
  home: 'Home', farm: 'Farm', lumberyard: 'Lumberyard', workshop: 'Workshop', brewery: 'Brewery', tavern: 'Tavern', clinic: 'Clinic', school: 'School',
  academy: 'Academy', market: 'Market', townhall: 'Town hall', watchhouse: 'Watch house', chapel: 'Chapel', plaza: 'Plaza', park: 'Park', forest: 'Forest',
  street: 'Streets', gate: 'Town gate',
};
export const placeKind = (kind) => PLACE_KIND[kind] || words(kind);

const POWER = {
  decree: ['Decree', 'may enact and repeal laws alone, without the lawmaking procedure'],
  command: ['Command', 'directs the enforcement units that answer to this office'],
  pardon: ['Pardon', 'may release prisoners and cancel sentences'],
  judge: ['Judge', 'decides cases when guilt is decided by a judge'],
};
export const powerLabel = (p) => (POWER[p] ? POWER[p][0] : words(p));
export const powerHint = (p) => (POWER[p] ? POWER[p][1] : '');

const DIARY_TONE = {
  kindness: 'warm', leisure: 'warm', family: 'warm', home: 'warm',
  work: 'plain', money: 'plain', health: 'plain',
  law: 'civic', politics: 'civic',
  crime: 'dark', hardship: 'dark', grief: 'dark',
};
export const diaryTone = (kind) => DIARY_TONE[kind] || 'plain';

const CHRONICLE_KIND = { law: 'Law', politics: 'Politics', economy: 'Economy', crime: 'Crime', people: 'People', research: 'Research', unrest: 'Unrest' };
export const chronicleKind = (k) => CHRONICLE_KIND[k] || words(k);

export const goodLabel = (g) => words(g);

export function courtText(court) {
  if (!court) return '';
  if (court.mode === 'summary') return 'The enforcer who makes the arrest decides guilt and applies the penalty.';
  if (court.mode === 'judge') return `The ${court.office} hears each case.`;
  if (court.mode === 'jury') return `A jury of ${court.size} drawn by lot decides each case.`;
  return words(court.mode);
}

const SHIFT = { split: 'day and evening', day: 'by day', evening: 'in the evening', night: 'by night' };
export const shiftText = (s) => SHIFT[s] || lower(s);

export function instrumentText(def) {
  if (!def) return '';
  const off = def.on === false ? ' (switched off)' : '';
  switch (def.kind) {
    case 'informer_reward': {
      const parts = [];
      if (def.share) parts.push(`${fmt.pct(def.share)} of the fine`);
      if (def.flat) parts.push(fmt.coins(def.flat));
      return `Informers are paid ${parts.join(' plus ') || 'nothing'} when a report leads to a conviction${off}.`;
    }
    case 'checkpoint': return `Checkpoints: enforcers stop and check everyone passing through certain places${off}.`;
    case 'registry': return `A register of ${lower(def.of)} is kept by the clerks${off}.`;
    case 'search': return `Homes of certain people are searched about ${fmt.num(def.per_week)} times a week${off}.`;
    case 'watchpost': return `Watch posts keep certain places under watch around the clock${off}.`;
    case 'inspectors': return `${fmt.int(def.count)} inspectors at ${fmt.perDay(def.wage)} watch the enforcers themselves${off}.`;
    default: return words(def.kind) + off;
  }
}

/** The condition attached to an instrument, if it has one. */
export const instrumentRule = (def) => (def ? def.places || def.who || '' : '');

export function billStateText(state, cal, nowSlot, officeName) {
  if (!state) return '';
  switch (state.state) {
    case 'queued': return 'Waiting for its next step to open';
    case 'voting': return `Being voted on; polls close ${cal.until(state.closes, nowSlot)}`;
    case 'assent': return `Awaiting assent${officeName ? ` from the ${officeName}` : ''}; a decision is due ${cal.until(state.due, nowSlot)}`;
    case 'passed': return 'Passed';
    case 'failed': return `Failed${state.reason ? `: ${state.reason}` : ''}`;
    default: return words(state.state);
  }
}

const STATUTE_STATUS = { draft: 'Draft', pending: 'Pending', active: 'In force', repealed: 'Repealed', rejected: 'Rejected' };
export const statuteStatus = (s) => STATUTE_STATUS[s] || words(s);

const FIELD = {
  agronomy: 'Farming', forestry: 'Forestry', craft: 'Crafts and brewing', medicine: 'Medicine', pedagogy: 'Teaching', building: 'Building',
  administration: 'Record-keeping', surveillance: 'Surveillance', arms: 'Arms', commerce: 'Trade',
};
export const fieldLabel = (f) => FIELD[f] || words(f);

export const sexWord = (sex, age) => (age < 16 ? (sex === 'female' ? 'girl' : 'boy') : sex === 'female' ? 'woman' : 'man');
