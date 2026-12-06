export function Widget(props: { n: number }) {
    return <div>{props.n}</div>;
}

export class Panel {
    render() {
        return <span />;
    }
}
