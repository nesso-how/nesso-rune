# Review

Recalls the concepts of the open project: from the name and the types of its relations, a person recalls the note and the connections of a concept, then says how it went from 1 to 4. It uses only what every plugin can.

- **Only the ratings are saved,** as `review.answer` records. When a concept is due follows from them, so the two can't disagree, undoing a rating removes one record, and reviews made on two computers add up. A later FSRS, or one fitted to the person, finds the whole history.
- **What is left of a round** also follows from the ratings, those given since it started. So undoing one shows its concept again, with the answer.
- **The dates** come from FSRS-7, for a 90% chance of recalling. It is written in `fsrs.ts` from its published formulas and default weights, because `ts-fsrs` doesn't start in PsychoScript, which has no `Symbol()`. A test compares it with the results of that library.
- **A concept in several projects has one date.**
- **A long history** slows down only the projects it is about, because the view reads just the ratings of the open one, and while that stays open calculates a date again only when the ratings of its concept change. The first drawing still calculates them all, in the time that a view can take: on our Linux server a project of 2,000 concepts can have about 65,000 ratings, and with more the view stops.
- **A round** has at most 20 concepts: first those that are due, from the oldest, then new ones, at most 10. With everything in it, as in the previous Nesso, a first round could be of 80.
- **"Again" brings the concept back at the end of the round,** until it is recalled.
- **The right panel doesn't give the answer away:** starting a round and rating both clear the selection. "Edit", next to the name once the answer is shown, selects the concept to correct it.
- **Without a note or a relation in the project** a concept isn't reviewed, because there is nothing to compare the answer with. The overview lists these too, so that one missing isn't a surprise.
