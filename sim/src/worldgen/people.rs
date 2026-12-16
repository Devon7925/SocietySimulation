//! The founding households: who lives with whom, their ages, their kin across households, and what each started
//! with. Preferences and tastes are drawn by `demography` for each person independently of all this.
use crate::types::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Head,
    Spouse,
    Child,
    /// A parent of the head, living with them.
    Elder,
    /// An adult sharing the household who is not kin.
    Mate,
}

#[derive(Clone, Copy, Debug)]
pub struct Member {
    pub age: f32,
    pub sex: Sex,
    pub role: Role,
}

/// A household as planned, before anyone in it exists.
#[derive(Clone, Debug)]
pub struct Folk {
    pub surname: String,
    pub members: Vec<Member>,
    /// The household the head's parents live in, if they live in town.
    pub kin_of: Option<usize>,
    /// What the household started with, as a multiple of the ordinary (drawn: unequal, and nothing more).
    pub wealth: f32,
}
impl Folk {
    pub fn working(&self) -> usize { self.members.iter().filter(|m| m.age >= ADULT_AGE && m.age < ELDER_AGE).count() }
    pub fn adults(&self) -> usize { self.members.iter().filter(|m| m.age >= ADULT_AGE).count() }
    pub fn head_age(&self) -> f32 { self.members.first().map(|m| m.age).unwrap_or(30.0) }
}

fn other(s: Sex) -> Sex { if s == Sex::Female { Sex::Male } else { Sex::Female } }
fn any_sex(w: &mut World) -> Sex { if w.rng.chance(0.5) { Sex::Female } else { Sex::Male } }

/// Children of a mother of this age: one to four, none older than she was at sixteen-and-a-bit.
fn children(w: &mut World, mother_age: f32, out: &mut Vec<Member>, most: i32) {
    let oldest = (mother_age - 17.0).min(17.0);
    if oldest < 0.0 { return; }
    let n = w.rng.int(1, most.max(1));
    for _ in 0..n {
        let age = w.rng.range(0.0, oldest.max(0.5));
        out.push(Member { age, sex: any_sex(w), role: Role::Child });
    }
}

fn one(w: &mut World, lo: f32, hi: f32) -> f32 { w.rng.range(lo, hi) }

/// Draw households until there are about `pop` people.
pub fn folk(w: &mut World, pop: u32) -> Vec<Folk> {
    let mut out: Vec<Folk> = Vec::new();
    let mut people = 0u32;
    while people < pop {
        let r = w.rng.f32();
        let mut m: Vec<Member> = Vec::new();
        if r < 0.36 {
            // A couple with children.
            let ma = one(w, 22.0, 52.0);
            m.push(Member { age: ma, sex: Sex::Female, role: Role::Head });
            m.push(Member { age: (ma + w.rng.gauss(2.0, 4.0)).clamp(18.0, 64.0), sex: Sex::Male, role: Role::Spouse });
            if w.rng.chance(0.5) { m.swap(0, 1); m[0].role = Role::Head; m[1].role = Role::Spouse; }
            children(w, ma, &mut m, 4);
        } else if r < 0.52 {
            // A couple on their own: young, or with their children grown and gone.
            let age = if w.rng.chance(0.25) { one(w, 60.0, 82.0) } else { one(w, 18.0, 59.0) };
            let s = any_sex(w);
            let mate = if w.rng.chance(0.95) { other(s) } else { s };
            m.push(Member { age, sex: s, role: Role::Head });
            m.push(Member { age: (age + w.rng.gauss(0.0, 4.0)).clamp(18.0, 90.0), sex: mate, role: Role::Spouse });
        } else if r < 0.70 {
            m.push(Member { age: one(w, 18.0, 59.0), sex: any_sex(w), role: Role::Head });
        } else if r < 0.77 {
            m.push(Member { age: one(w, 60.0, 88.0), sex: any_sex(w), role: Role::Head });
        } else if r < 0.84 {
            // One parent and children.
            let age = one(w, 20.0, 50.0);
            m.push(Member { age, sex: if w.rng.chance(0.75) { Sex::Female } else { Sex::Male }, role: Role::Head });
            children(w, age, &mut m, 3);
        } else if r < 0.92 {
            // Three generations.
            let ma = one(w, 24.0, 48.0);
            m.push(Member { age: ma, sex: Sex::Female, role: Role::Head });
            m.push(Member { age: (ma + w.rng.gauss(2.0, 3.0)).clamp(18.0, 64.0), sex: Sex::Male, role: Role::Spouse });
            if w.rng.chance(0.5) { m.swap(0, 1); m[0].role = Role::Head; m[1].role = Role::Spouse; }
            children(w, ma, &mut m, 3);
            let head = m[0].age;
            m.push(Member { age: (head + w.rng.range(20.0, 34.0)).min(95.0), sex: any_sex(w), role: Role::Elder });
        } else {
            // Two or three adults sharing.
            let n = w.rng.int(2, 3);
            for k in 0..n { m.push(Member { age: one(w, 18.0, 40.0), sex: any_sex(w), role: if k == 0 { Role::Head } else { Role::Mate } }); }
        }
        let surname = crate::demography::family_name(w);
        let wealth = w.rng.gauss(0.0, 0.85).exp();
        people += m.len() as u32;
        let me = out.len();
        out.push(Folk { surname, members: m, kin_of: None, wealth });
        // Grown children of an older household often live in town too, in households of their own.
        let head = out[me].head_age();
        if head >= 42.0 && people < pop && w.rng.chance(0.45) {
            let n = w.rng.int(1, 2);
            for _ in 0..n {
                if people >= pop { break; }
                let age = (head - w.rng.range(20.0, 32.0)).max(18.0);
                let mut c = vec![Member { age, sex: any_sex(w), role: Role::Head }];
                if w.rng.chance(0.5) {
                    let s = other(c[0].sex);
                    c.push(Member { age: (age + w.rng.gauss(0.0, 3.0)).clamp(18.0, 60.0), sex: s, role: Role::Spouse });
                    if w.rng.chance(0.5) { let mother_age = if c[0].sex == Sex::Female { c[0].age } else { c[1].age }; children(w, mother_age, &mut c, 2); }
                }
                people += c.len() as u32;
                let surname = out[me].surname.clone();
                let wealth = w.rng.gauss(0.0, 0.85).exp();
                out.push(Folk { surname, members: c, kin_of: Some(me), wealth });
            }
        }
    }
    out
}

/// Make the people of a household (already housed) and tie their kin within it.
pub fn people_of(w: &mut World, h: HouseholdId, f: &Folk, taste: Taste) -> Vec<PersonId> {
    let mut ids = Vec::new();
    for m in &f.members {
        let p = crate::demography::new_person(w, h, Some(m.sex), m.age, &f.surname);
        let mut t = taste;
        for v in t.iter_mut() { *v = (*v + w.rng.gauss(0.0, 0.25)).clamp(-1.0, 1.0); }
        w.persons[p.ix()].taste = t;
        ids.push(p);
    }
    let head = ids[0];
    let spouse = f.members.iter().position(|m| m.role == Role::Spouse).map(|i| ids[i]);
    if let Some(s) = spouse {
        w.persons[head.ix()].spouse = Some(s);
        w.persons[s.ix()].spouse = Some(head);
        // Fond of each other, by chance how much.
        let a = crate::rng::Rng::keyed(w.seed ^ 0x5B0_5E, head.0, s.0 as u64).range(0.0, 1.0);
        w.persons[head.ix()].befriend(s, a);
        w.persons[s.ix()].befriend(head, a);
    }
    // The children are the head's, and the spouse's if there is one.
    let (mother, father) = {
        let pair = [Some(head), spouse];
        let mother = pair.iter().flatten().copied().find(|p| w.persons[p.ix()].sex == Sex::Female);
        let father = pair.iter().flatten().copied().find(|p| w.persons[p.ix()].sex == Sex::Male);
        (mother, father)
    };
    for (i, m) in f.members.iter().enumerate() {
        if m.role != Role::Child { continue; }
        let c = ids[i];
        let parent = mother.or(father).unwrap_or(head);
        let (genes, prefs) = crate::demography::inherit(w, parent, if mother.is_some() { father } else { None });
        let p = &mut w.persons[c.ix()];
        p.genes = genes;
        p.prefs = prefs;
        p.mother = mother;
        p.father = father;
        if let Some(x) = mother { w.persons[x.ix()].children.push(c); }
        if let Some(x) = father { w.persons[x.ix()].children.push(c); }
        for x in [mother, father].into_iter().flatten() { crate::demography::bond(w, x, c); }
    }
    // An elder living with them is the head's parent.
    if let Some(i) = f.members.iter().position(|m| m.role == Role::Elder) {
        let e = ids[i];
        if w.persons[e.ix()].sex == Sex::Female { w.persons[head.ix()].mother = Some(e); } else { w.persons[head.ix()].father = Some(e); }
        w.persons[e.ix()].children.push(head);
        crate::demography::bond(w, e, head);
    }
    ids
}

/// The head of a household that grew out of another is a child of that household's head couple.
pub fn tie_kin(w: &mut World, child_head: PersonId, parents_head: PersonId) {
    let spouse = w.persons[parents_head.ix()].spouse;
    for p in [Some(parents_head), spouse].into_iter().flatten() {
        let (sex, age_gap) = (w.persons[p.ix()].sex, (w.persons[child_head.ix()].birth_day - w.persons[p.ix()].birth_day) as f32 / DAYS_PER_YEAR as f32);
        if age_gap < 15.0 { continue; }
        let c = &mut w.persons[child_head.ix()];
        if sex == Sex::Female && c.mother.is_none() { c.mother = Some(p); } else if sex == Sex::Male && c.father.is_none() { c.father = Some(p); } else { continue; }
        w.persons[p.ix()].children.push(child_head);
        crate::demography::bond(w, p, child_head);
    }
}
