// A plugin with every component, for the scenes and the tests.
import nesso, { Button, Column, Row, Text } from "nesso";

type Context = { project: string; selection: string[] };

const Buttons = ({ onPress }: { onPress: () => void }) => (
  <Row gap={8} wrap>
    <Button variant="primary" onPress={onPress}>Start</Button>
    <Button onPress={onPress}>Show answer</Button>
    <Button variant="ghost" onPress={onPress}>Skip</Button>
    <Button disabled onPress={onPress}>Undo</Button>
  </Row>
);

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
      <Buttons onPress={press} />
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
    </Column>
  ),
};
