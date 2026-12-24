// A plugin with every component, for the scenes and the tests.
import nesso, { Button, Column, Group, Item, Note, Progress, Row, Text } from "nesso";

type Context = { project: string; selection: string[] };

const Buttons = ({ onPress }: { onPress: () => void }) => (
  <Row gap={8} wrap>
    <Button variant="primary" onPress={onPress}>Start</Button>
    <Button onPress={onPress}>Show answer</Button>
    <Button variant="ghost" onPress={onPress}>Skip</Button>
    <Button disabled onPress={onPress}>Undo</Button>
  </Row>
);

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;

const Rates = ({ onPress }: { onPress: () => void }) => (
  <Row gap={8} wrap>
    <Button shortcut="Space" onPress={onPress}>Show note</Button>
    {[["Again", MINUTE], ["Hard", 14 * 60 * MINUTE], ["Good", 5 * DAY], ["Easy", 54 * DAY]].map(([label, away], i) => (
      <Button key={label} shortcut={`${i + 1}`} detail={nesso.fromNow(nesso.now() + away)} onPress={onPress}>{label}</Button>
    ))}
    <Button variant="ghost" shortcut="Escape" onPress={onPress}>End the round</Button>
  </Row>
);

let open = true;
const Later = ({ onPress }: { onPress: () => void }) => (
  <Group title="Later" detail={3} open={open} onToggle={() => { open = !open; }}>
    <Item color="sage" detail={nesso.fromNow(nesso.now() + 4 * DAY)} onPress={onPress}>Attention</Item>
    <Item color="sky" selected detail={nesso.fromNow(nesso.now() + 9 * DAY)} onPress={onPress}>Sleep</Item>
    <Item detail={nesso.fromNow(nesso.now() + 21 * DAY)} onPress={onPress}>A name too long for the row it is in, which is cut where the date starts</Item>
  </Group>
);

const NOTE = `Without review we forget most of what we learn **within days**.

- it costs *less* than [studying](https://nesso.how) it all at once
- it works better`;

let pressed = 0;
const press = () => {
  pressed += 1;
};

export const views = {
  all: (_: unknown, { project }: Context) => (
    <Column gap={24} padding={32}>
      <Column gap={6}>
        <Text size="title">{nesso.get(project, ["name"]).fields.name}</Text>
        <Text color="muted">
          {nesso.list("membership", { project: { "@id": project } }, []).length} concepts, pressed {pressed} times
        </Text>
      </Column>
      <Progress label="2 left" value={0.8} />
      <Buttons onPress={press} />
      <Rates onPress={press} />
      <Note>{NOTE}</Note>
      <Later onPress={press} />
      {(["start", "center", "end", "stretch"] as const).map((align) => (
        <Row key={align} gap={8} align={align}>
          <Text>A text that is longer than its line goes on in the next one, and pushes nothing out.</Text>
          <Column gap={2} align={align}>
            <Text>Also in a column with another one</Text>
            <Text size="small" color="muted">{align}</Text>
          </Column>
          <Text>Short</Text>
          <Button onPress={press}>Rate</Button>
        </Row>
      ))}
      {pressed > 0 && <Text color="sage">Only after a press</Text>}
    </Column>
  ),
};

export const sections = {
  all: (_: unknown, { selection }: Context) => (
    <Column gap={12} align="stretch">
      <Text>{nesso.get(selection[0], ["name"]).fields.name} comes back in 3 days, after it was recalled twice.</Text>
      <Buttons onPress={() => nesso.select([])} />
      <Note>{NOTE}</Note>
      <Later onPress={() => nesso.select([])} />
    </Column>
  ),
};
